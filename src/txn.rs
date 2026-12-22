//! Global (distributed, XA) transactions.
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::rpc::{msg, op};
use crate::ttc::codec::Read;

/// Global transaction identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Xid {
    pub format_id: u32,
    /// Global transaction id, at most 64 bytes.
    pub global_id: Vec<u8>,
    /// Branch qualifier, at most 64 bytes.
    pub branch: Vec<u8>,
}

impl Xid {
    pub fn new(format_id: u32, global_id: impl Into<Vec<u8>>, branch: impl Into<Vec<u8>>) -> Result<Xid> {
        let x = Xid { format_id, global_id: global_id.into(), branch: branch.into() };
        if x.global_id.is_empty() || x.global_id.len() > 64 || x.branch.len() > 64 {
            return Err(Error::Usage("global id must have 1 to 64 bytes and the branch at most 64".into()));
        }
        Ok(x)
    }
    /// Fixed 128-byte wire form.
    fn data(&self) -> Vec<u8> {
        let mut v = [&self.global_id[..], &self.branch[..]].concat();
        v.resize(128, 0);
        v
    }
}

/// How [`Connection::xa_start`] attaches to the branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XaStart {
    New,
    Join,
    Resume,
    /// Turns the current local transaction into a global one.
    Promote,
}

/// Transaction isolation and coupling for new branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct XaOptions {
    pub read_only: bool,
    pub serializable: bool,
    /// Branches do not share locks.
    pub loose: bool,
    /// Seconds a detached branch stays resumable (or, for join and resume, the wait for it).
    pub timeout: u32,
}

/// Outcome of the prepare phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prepared {
    /// The branch must be committed or rolled back.
    Ready,
    /// Nothing was changed; the branch is already finished.
    ReadOnly,
}

const COMMIT: i64 = 1;
const ABORT: i64 = 2;
const PREPARE: i64 = 3;
const FORGET: i64 = 4;

impl Connection {
    /// Starts, joins or resumes a transaction branch.
    pub fn xa_start(&self, xid: &Xid, how: XaStart, o: XaOptions) -> Result<()> {
        let mut flags = match how {
            XaStart::New => 1,
            XaStart::Join => 2,
            XaStart::Resume => 4,
            XaStart::Promote => 8,
        };
        for (on, bit) in [(o.read_only, 0x100), (o.serializable, 0x400), (o.loose, 0x10000)] {
            if on {
                flags |= bit;
            }
        }
        self.switch(1, xid, flags, o.timeout)
    }

    /// Detaches from the branch. A suspended branch can only be resumed by [`XaStart::Resume`].
    pub fn xa_end(&self, xid: &Xid, suspend: bool) -> Result<()> {
        self.switch(2, xid, if suspend { 0x10_0000 } else { 0 }, 0)
    }

    fn switch(&self, opcode: i64, xid: &Xid, flags: i64, timeout: u32) -> Result<()> {
        let mut ctx = self.xa_context().lock().unwrap();
        let mut c = self.lock()?;
        let mut b = c
            .builder(op::XA_START)?
            .int("xidopc", opcode)
            .int("xidfmt", xid.format_id as i64)
            .int("xidgln", xid.global_id.len() as i64)
            .int("xidbln", xid.branch.len() as i64)
            .text("xidxid", "xidlen", &xid.data())
            .int("xidflg", flags)
            .int("xidtim", timeout as i64)
            .data("xidapp", c.writer().ub4(0).buf.clone())
            .out("xidtxn")
            .out("xidtxl");
        if opcode == 2 {
            if ctx.is_empty() {
                return Err(Error::Usage("no transaction branch is active".into()));
            }
            b = b.text("xidctx", "xidctl", &ctx);
        }
        let mut new = vec![];
        c.call(op::XA_START, b, &mut |c, m| {
            if m == msg::PARAMETER {
                c.net.ub4()?;
                let n = c.net.ub2()? as usize;
                new = c.net.bytes(n)?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()?;
        *ctx = new;
        Ok(())
    }

    fn change(&self, opcode: i64, state: i64, xid: Option<&Xid>) -> Result<u32> {
        let ctx = self.xa_context().lock().unwrap();
        let mut c = self.lock()?;
        let mut b = c.builder(op::XA_END)?.int("txnopc", opcode).int("txnins", state).out("txnous");
        if !ctx.is_empty() {
            b = b.text("txnctx", "txnctl", &ctx);
        }
        if let Some(x) = xid {
            b = b
                .int("txnfmt", x.format_id as i64)
                .int("txngln", x.global_id.len() as i64)
                .int("txnbln", x.branch.len() as i64)
                .text("txnxid", "txnlen", &x.data());
        }
        let mut out = 0;
        c.call(op::XA_END, b, &mut |c, m| {
            if m == msg::PARAMETER {
                out = c.net.ub4()?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()?;
        Ok(out)
    }

    /// First phase of the two-phase commit.
    pub fn xa_prepare(&self, xid: &Xid) -> Result<Prepared> {
        match self.change(PREPARE, 0, Some(xid))? {
            1 => Ok(Prepared::Ready),
            4 => Ok(Prepared::ReadOnly),
            s => Err(unexpected("prepare", s)),
        }
    }
    /// Commits a branch, either in one phase or after [`Connection::xa_prepare`].
    pub fn xa_commit(&self, xid: &Xid, one_phase: bool) -> Result<()> {
        match (one_phase, self.change(COMMIT, if one_phase { 4 } else { 2 }, Some(xid))?) {
            (true, 2 | 4) | (false, 5) => Ok(()),
            (_, s) => Err(unexpected("commit", s)),
        }
    }
    pub fn xa_rollback(&self, xid: &Xid) -> Result<()> {
        match self.change(ABORT, 3, Some(xid))? {
            3 => Ok(()),
            s => Err(unexpected("rollback", s)),
        }
    }
    /// Discards the record of a heuristically completed branch.
    pub fn xa_forget(&self, xid: &Xid) -> Result<()> {
        match self.change(FORGET, 5, Some(xid))? {
            5 => Ok(()),
            s => Err(unexpected("forget", s)),
        }
    }
    /// Lists prepared branches awaiting a decision. Needs SELECT on `DBA_PENDING_TRANSACTIONS`.
    pub fn xa_recover(&self) -> Result<Vec<Xid>> {
        self.query("select formatid, globalid, branchid from dba_pending_transactions", &())?
            .map(|r| {
                let r = r?;
                Ok(Xid { format_id: r.get(0)?, global_id: r.get(1)?, branch: r.get::<Option<Vec<u8>>>(2)?.unwrap_or_default() })
            })
            .collect()
    }
}

fn unexpected(what: &str, state: u32) -> Error {
    match state {
        8 => Error::Usage(format!("{what}: the transaction branch timed out")),
        3 => Error::Usage(format!("{what}: the transaction branch was rolled back")),
        s => Error::proto(format!("unexpected transaction state {s} after {what}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xid_is_padded() {
        let x = Xid::new(7, *b"gid", *b"br").unwrap();
        let d = x.data();
        assert_eq!((d.len(), &d[..6]), (128, &b"gidbr\0"[..]));
        assert!(Xid::new(1, vec![], vec![]).is_err());
        assert!(Xid::new(1, vec![0; 65], vec![]).is_err());
    }
}

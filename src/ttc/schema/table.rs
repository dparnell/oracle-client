//! Wire schema of the native client call layer.
//!
//! Generated from the argument descriptors that the native clients carry for their own marshaller (see
//! docs/protocol/05-native-call-schema.md): 21.9, and 11.2.0.4 for calls that 21.9 no longer has. Field order is
//! wire order. `ver` is the minimum negotiated TTC field version at which the field is present.

use super::Field;

/// `piecls` - argument block of function 8 (`OCLOSE`).
pub static OP_8: &[Field] = &[
    Field { name: "clscid", ty: super::Ty::Sword, flags: 0x0001, ver: 0 },
];

/// `piedsa` - argument block of function 43 (`ODSCRARR`).
pub static OP_43: &[Field] = &[
    Field { name: "dsacid", ty: super::Ty::Sword, flags: 0x0001, ver: 0 },
    Field { name: "dsapos", ty: super::Ty::Sword, flags: 0x000e, ver: 0 },
    Field { name: "dsarnit", ty: super::Ty::Ub2, flags: 0x0812, ver: 0 },
    Field { name: "dsauds", ty: super::Ty::Struct(639), flags: 0x0812, ver: 0 },
    Field { name: "dsanuds", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "dsarnuds", ty: super::Ty::Ub2, flags: 0x0816, ver: 0 },
    Field { name: "dsanmb", ty: super::Ty::Chr, flags: 0x0812, ver: 0 },
    Field { name: "dsanml", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "dsarnml", ty: super::Ty::Ub2, flags: 0x0816, ver: 0 },
];

/// `piever` - argument block of function 59 (`OVERSION`).
pub static OP_59: &[Field] = &[
    Field { name: "vertxt", ty: super::Ty::Chr, flags: 0x0912, ver: 0 },
    Field { name: "vertxtl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "vertxtr", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "vernump", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "verformat", ty: super::Ty::Ub4, flags: 0x0500, ver: 11 },
];

/// `piek2rpc` - argument block of function 67 (`OK2RPC`).
pub static OP_67: &[Field] = &[
    Field { name: "k2rpccur", ty: super::Ty::Sword, flags: 0x0101, ver: 0 },
    Field { name: "k2rpctyp", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "k2rpci4", ty: super::Ty::Sb4, flags: 0x0512, ver: 0 },
    Field { name: "k2rpci4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "k2rpci1", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "k2rpci1l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "k2rpcis", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "k2rpcisl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "k2rpco4", ty: super::Ty::Sb4, flags: 0x0912, ver: 0 },
    Field { name: "k2rpco4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "k2rpco4r", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "k2rpco1", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "k2rpco1l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "k2rpco1r", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "k2rpcos", ty: super::Ty::Chr, flags: 0x0912, ver: 0 },
    Field { name: "k2rpcosl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "k2rpcosr", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "k2rpciub4", ty: super::Ty::Ub4, flags: 0x0512, ver: 8 },
    Field { name: "k2rpciub4l", ty: super::Ty::Sword, flags: 0x0103, ver: 8 },
    Field { name: "k2rpcoub4", ty: super::Ty::Ub4, flags: 0x0912, ver: 8 },
    Field { name: "k2rpcoub4l", ty: super::Ty::Sword, flags: 0x0103, ver: 8 },
    Field { name: "k2rpcoub4r", ty: super::Ty::Ub2, flags: 0x0916, ver: 8 },
];

/// `pieoko` - argument block of function 92 (`OKOD`).
pub static OP_92: &[Field] = &[
    Field { name: "okooper", ty: super::Ty::Sword, flags: 0x000a, ver: 0 },
    Field { name: "okocnt", ty: super::Ty::Ub4, flags: 0x0d12, ver: 0 },
    Field { name: "okoety", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "okorfp", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "okorfr", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "okofdo", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "okofdl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "okorep", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "okorer", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "okoalst", ty: super::Ty::Ub2, flags: 0x0912, ver: 0 },
    Field { name: "okoalsl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "okoacnt", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
];

/// `pieal8` - argument block of function 94 (`OALL8`).
pub static OP_94: &[Field] = &[
    Field { name: "al8opt", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "al8csr", ty: super::Ty::Sword, flags: 0x0101, ver: 0 },
    Field { name: "al8sqlp", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "al8sqll", ty: super::Ty::Sword, flags: 0x200004, ver: 0 },
    Field { name: "al8i4", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "al8i4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "al8o4", ty: super::Ty::Ub4, flags: 0x4912, ver: 0 },
    Field { name: "al8o4l", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "al8pfbsz", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "al8pfurc", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "al8mls", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "al8bno", ty: super::Ty::Oac, flags: 0x0512, ver: 0 },
    Field { name: "al8bnn", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "al8app", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "al8txn", ty: super::Ty::Ub1, flags: 0x4912, ver: 0 },
    Field { name: "al8txl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "al8kv", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "al8kvl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "al8doac", ty: super::Ty::Oac, flags: 0x0512, ver: 1 },
    Field { name: "al8dnac", ty: super::Ty::Sword, flags: 0x0103, ver: 1 },
    Field { name: "al8regid", ty: super::Ty::Ub4, flags: 0x0500, ver: 4 },
    Field { name: "al8objlist", ty: super::Ty::Ub1, flags: 0x4912, ver: 4 },
    Field { name: "al8objlen", ty: super::Ty::Ub4, flags: 0x0916, ver: 4 },
    Field { name: "al8blv", ty: super::Ty::Ub4, flags: 0x0512, ver: 5 },
    Field { name: "al8blvl", ty: super::Ty::Ub4, flags: 0x0503, ver: 5 },
    Field { name: "al8dnam", ty: super::Ty::Ub1, flags: 0x0512, ver: 5 },
    Field { name: "al8dnaml", ty: super::Ty::Ub4, flags: 0x0503, ver: 5 },
    Field { name: "al8regid_msb", ty: super::Ty::Ub4, flags: 0x0500, ver: 5 },
    Field { name: "al8pidmlrc", ty: super::Ty::Ub8, flags: 0x0912, ver: 7 },
    Field { name: "al8pidmlrcbl", ty: super::Ty::Ub4, flags: 0x0103, ver: 7 },
    Field { name: "al8pidmlrcl", ty: super::Ty::Ub4, flags: 0x0916, ver: 7 },
    Field { name: "al8sqlsig", ty: super::Ty::Ub1, flags: 0x0512, ver: 8 },
    Field { name: "al8sqlsigl", ty: super::Ty::Ub4, flags: 0x0503, ver: 8 },
    Field { name: "al8sqlid", ty: super::Ty::Chr, flags: 0x0912, ver: 8 },
    Field { name: "al8sqlidbl", ty: super::Ty::Ub4, flags: 0x0103, ver: 8 },
    Field { name: "al8sqlidl", ty: super::Ty::Ub4, flags: 0x0916, ver: 8 },
    Field { name: "al8chunkids", ty: super::Ty::Ub4, flags: 0x0512, ver: 9 },
    Field { name: "al8chunkidsl", ty: super::Ty::Ub4, flags: 0x0103, ver: 9 },
];

/// `pielob` - argument block of function 96 (`OLOBOPS`).
pub static OP_96: &[Field] = &[
    Field { name: "lobsrc", ty: super::Ty::Ub1, flags: 0x0d12, ver: 0 },
    Field { name: "lobslen", ty: super::Ty::Sword, flags: 0x800003, ver: 0 },
    Field { name: "lobdst", ty: super::Ty::Ub1, flags: 0x0d12, ver: 0 },
    Field { name: "lobdlen", ty: super::Ty::Sword, flags: 0x40103, ver: 0 },
    Field { name: "lobsoff_oldub4", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "lobdoff_oldub4", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "lobchr", ty: super::Ty::Ub2, flags: 0x0d12, ver: 0 },
    Field { name: "lobamt_oldub4", ty: super::Ty::Ub4, flags: 0x0d12, ver: 0 },
    Field { name: "lobnull", ty: super::Ty::Sb1, flags: 0x0912, ver: 0 },
    Field { name: "lobops", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "lobscn", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "lobscnl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "lobsoff", ty: super::Ty::Ub8, flags: 0x0100, ver: 3 },
    Field { name: "lobdoff", ty: super::Ty::Ub8, flags: 0x0100, ver: 3 },
    Field { name: "lobamt", ty: super::Ty::Ub8, flags: 0x0d12, ver: 3 },
    Field { name: "lobsrcarr", ty: super::Ty::Ub1, flags: 0x0d12, ver: 4 },
    Field { name: "lobsrcarrlen", ty: super::Ty::Sword, flags: 0x800103, ver: 4 },
    Field { name: "lobamtarr", ty: super::Ty::Ub8, flags: 0x0512, ver: 4 },
    Field { name: "lobamtarrlen", ty: super::Ty::Sword, flags: 0x40103, ver: 4 },
    Field { name: "lobsoffarr", ty: super::Ty::Ub8, flags: 0x0512, ver: 4 },
    Field { name: "lobsoffarrlen", ty: super::Ty::Sword, flags: 0x0103, ver: 4 },
];

/// `piedny` - argument block of function 98 (`ODNY`).
pub static OP_98: &[Field] = &[
    Field { name: "dnytyp", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "dnycsr", ty: super::Ty::Sword, flags: 0x0101, ver: 0 },
    Field { name: "dnysqlp", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "dnysqll", ty: super::Ty::Sword, flags: 0x0004, ver: 0 },
    Field { name: "dnysqlt", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "dnyuds", ty: super::Ty::Struct(639), flags: 0x4912, ver: 0 },
    Field { name: "dnyrnuds", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piexid` - argument block of function 103 (`OTXSE`).
pub static OP_103: &[Field] = &[
    Field { name: "xidopc", ty: super::Ty::Sword, flags: 0x000a, ver: 0 },
    Field { name: "xidctx", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "xidctl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "xidfmt", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "xidgln", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "xidbln", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "xidxid", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "xidlen", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "xidflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "xidtim", ty: super::Ty::Sword, flags: 0x010a, ver: 0 },
    Field { name: "xidapp", ty: super::Ty::Ub4, flags: 0x0d12, ver: 0 },
    Field { name: "xidtxn", ty: super::Ty::Ub1, flags: 0x4912, ver: 0 },
    Field { name: "xidtxl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "xidinm", ty: super::Ty::Chr, flags: 0x0512, ver: 5 },
    Field { name: "xidinl", ty: super::Ty::Sword, flags: 0x0103, ver: 5 },
    Field { name: "xidxnm", ty: super::Ty::Chr, flags: 0x0512, ver: 5 },
    Field { name: "xidxnl", ty: super::Ty::Sword, flags: 0x0103, ver: 5 },
];

/// `pietxn` - argument block of function 104 (`OTXEN`).
pub static OP_104: &[Field] = &[
    Field { name: "txnopc", ty: super::Ty::Sword, flags: 0x000a, ver: 0 },
    Field { name: "txnctx", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "txnctl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "txnfmt", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "txngln", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "txnbln", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "txnxid", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "txnlen", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "txntim", ty: super::Ty::Sword, flags: 0x010a, ver: 0 },
    Field { name: "txnins", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "txnous", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "txnflg", ty: super::Ty::Ub4, flags: 0x0509, ver: 4 },
];

/// `piecca` - argument block of function 105 (`OCCA`).
pub static OP_105: &[Field] = &[
    Field { name: "ccacsn", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "ccacnl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
];

/// `pieauth` - argument block of function 115 (`OAUTH`).
pub static OP_115: &[Field] = &[
    Field { name: "authusr", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "authusrl", ty: super::Ty::Sword, flags: 0x0004, ver: 0 },
    Field { name: "authflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "authivl", ty: super::Ty::Struct(407), flags: 0x0512, ver: 0 },
    Field { name: "authivln", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "authovl", ty: super::Ty::Struct(407), flags: 0x4912, ver: 0 },
    Field { name: "authovln", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `pieauth` - argument block of function 118 (`OSESSKEY`).
pub static OP_118: &[Field] = &[
    Field { name: "authusr", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "authusrl", ty: super::Ty::Sword, flags: 0x0004, ver: 0 },
    Field { name: "authflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "authivl", ty: super::Ty::Struct(407), flags: 0x0512, ver: 0 },
    Field { name: "authivln", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "authovl", ty: super::Ty::Struct(407), flags: 0x4912, ver: 0 },
    Field { name: "authovln", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piedsy` - argument block of function 119 (`ODSY`).
pub static OP_119: &[Field] = &[
    Field { name: "dsyonam", ty: super::Ty::Chr, flags: 0x0412, ver: 0 },
    Field { name: "dsyolen", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "dsytyp", ty: super::Ty::Ub1, flags: 0x0100, ver: 0 },
    Field { name: "dsylvl", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "dsybfp", ty: super::Ty::Struct(458), flags: 0x4912, ver: 0 },
    Field { name: "dsybfl", ty: super::Ty::Ub2, flags: 0x0816, ver: 0 },
    Field { name: "dsyflag", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
];

/// `piecca` - argument block of function 120 (`OCANA`).
pub static OP_120: &[Field] = &[
    Field { name: "ccacsn", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "ccacnl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
];

/// `pieaqe` - argument block of function 121 (`OAQEQ`).
pub static OP_121: &[Field] = &[
    Field { name: "aqeqnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqeqnl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqempr", ty: super::Ty::Struct(462), flags: 0x0400, ver: 0 },
    Field { name: "aqerec", ty: super::Ty::Struct(431), flags: 0x0512, ver: 0 },
    Field { name: "aqerel", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqevis", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqermi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqerml", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqeseq", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqetoi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqetol", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqever", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "aqepay", ty: super::Ty::Struct(74), flags: 0x0512, ver: 0 },
    Field { name: "aqeraw", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqeral", ty: super::Ty::Ub4, flags: 0x800103, ver: 0 },
    Field { name: "aqemsi", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "aqemsl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqeflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "aqeext", ty: super::Ty::Struct(431), flags: 0x4912, ver: 1 },
    Field { name: "aqeexl", ty: super::Ty::Ub2, flags: 0x0916, ver: 1 },
    Field { name: "aqeex2", ty: super::Ty::Struct(431), flags: 0x0512, ver: 1 },
    Field { name: "aqee2l", ty: super::Ty::Sword, flags: 0x0103, ver: 1 },
    Field { name: "aqessn", ty: super::Ty::Ub1, flags: 0x0512, ver: 2 },
    Field { name: "aqelss", ty: super::Ty::Sword, flags: 0x0103, ver: 2 },
    Field { name: "aqeack", ty: super::Ty::Ub1, flags: 0x0912, ver: 2 },
    Field { name: "aqemal", ty: super::Ty::Sword, flags: 0x0103, ver: 2 },
    Field { name: "aqelac", ty: super::Ty::Ub2, flags: 0x0916, ver: 2 },
    Field { name: "aqecor", ty: super::Ty::Chr, flags: 0x0512, ver: 4 },
    Field { name: "aqecol", ty: super::Ty::Sword, flags: 0x0104, ver: 4 },
    Field { name: "aqesnm", ty: super::Ty::Chr, flags: 0x0512, ver: 4 },
    Field { name: "aqesnl", ty: super::Ty::Sword, flags: 0x0104, ver: 4 },
    Field { name: "aqesdr", ty: super::Ty::Chr, flags: 0x0512, ver: 4 },
    Field { name: "aqesdl", ty: super::Ty::Sword, flags: 0x0104, ver: 4 },
    Field { name: "aqecsid", ty: super::Ty::Ub2, flags: 0x0d12, ver: 4 },
    Field { name: "aqencsid", ty: super::Ty::Ub2, flags: 0x0d12, ver: 4 },
    Field { name: "aqepayjson", ty: super::Ty::Struct(119), flags: 0x0512, ver: 14 },
];

/// `pieaqd` - argument block of function 122 (`OAQDQ`).
pub static OP_122: &[Field] = &[
    Field { name: "aqdqnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqdqnl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqdmpr", ty: super::Ty::Struct(462), flags: 0x4912, ver: 0 },
    Field { name: "aqdmpl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "aqdrec", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "aqdrel", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "aqdcnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqdcnl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqdmod", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqdnav", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqdvis", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqdwai", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqdsmi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqdsml", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqdcor", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqdcol", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqdtoi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqdtol", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqdver", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "aqdpay", ty: super::Ty::Struct(74), flags: 0x0912, ver: 0 },
    Field { name: "aqdmsi", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "aqdmsl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqdflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "aqdcnd", ty: super::Ty::Chr, flags: 0x0512, ver: 1 },
    Field { name: "aqdcdl", ty: super::Ty::Sword, flags: 0x0104, ver: 1 },
    Field { name: "aqdext", ty: super::Ty::Struct(431), flags: 0x0512, ver: 1 },
    Field { name: "aqdexl", ty: super::Ty::Sword, flags: 0x0103, ver: 1 },
    Field { name: "aqdpayjson", ty: super::Ty::Struct(119), flags: 0x0912, ver: 14 },
    Field { name: "aqdshr", ty: super::Ty::Ub4, flags: 0x0509, ver: 16 },
];

/// `piekpn` - argument block of function 125 (`OKPN`).
pub static OP_125: &[Field] = &[
    Field { name: "kpnopc", ty: super::Ty::Ub1, flags: 0x0100, ver: 0 },
    Field { name: "kpnmod", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "kpnusr", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "kpnusrl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kpnloc", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "kpnlocl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kpnsuba", ty: super::Ty::Struct(455), flags: 0x0512, ver: 0 },
    Field { name: "kpnsubn", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kpnprs", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "kpnver", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "kpnret", ty: super::Ty::Struct(535), flags: 0x4912, ver: 4 },
    Field { name: "kpnrl", ty: super::Ty::Ub4, flags: 0x0916, ver: 4 },
    Field { name: "kpngret", ty: super::Ty::Struct(585), flags: 0x4912, ver: 5 },
    Field { name: "kpngrl", ty: super::Ty::Ub4, flags: 0x0916, ver: 5 },
    Field { name: "kpninst", ty: super::Ty::Struct(625), flags: 0x4912, ver: 7 },
    Field { name: "kpninstl", ty: super::Ty::Ub4, flags: 0x0916, ver: 7 },
    Field { name: "kpngcret", ty: super::Ty::Struct(624), flags: 0x4912, ver: 7 },
    Field { name: "kpngcretl", ty: super::Ty::Ub4, flags: 0x0916, ver: 7 },
    Field { name: "kpncid", ty: super::Ty::Chr, flags: 0x0912, ver: 7 },
    Field { name: "kpncidbl", ty: super::Ty::Sword, flags: 0x0103, ver: 7 },
    Field { name: "kpncidl", ty: super::Ty::Ub2, flags: 0x0916, ver: 7 },
];

/// `pieaql` - argument block of function 126 (`OAQLS`).
pub static OP_126: &[Field] = &[
    Field { name: "aqlals", ty: super::Ty::Struct(431), flags: 0x0512, ver: 0 },
    Field { name: "aqlall", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqlwai", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqlrag", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "aqlral", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "aqlflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "aqlfl2", ty: super::Ty::Ub4, flags: 0x0d12, ver: 4 },
];

/// `pieotc` - argument block of function 127 (`OOTCM`).
pub static OP_127: &[Field] = &[
    Field { name: "otcact", ty: super::Ty::Sword, flags: 0x000a, ver: 0 },
    Field { name: "otcndb", ty: super::Ty::Sword, flags: 0x000a, ver: 0 },
    Field { name: "otcxid", ty: super::Ty::Ub4, flags: 0x0412, ver: 0 },
    Field { name: "otcxln", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "otcdbn", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "otcdbl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "otcdil", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "otcoln", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "otcost", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "otcosl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "otcoil", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "otcoal", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "otccst", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "otccsl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "otccil", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "otccal", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "otccmt", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "otccml", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "otcdat", ty: super::Ty::Struct(431), flags: 0x0412, ver: 0 },
    Field { name: "otcdln", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
];

/// `piedpp` - argument block of function 128 (`ODPP`).
pub static OP_128: &[Field] = &[
    Field { name: "dppopc", ty: super::Ty::Ub4, flags: 0x0409, ver: 0 },
    Field { name: "dppiparm", ty: super::Ty::Struct(431), flags: 0x0512, ver: 0 },
    Field { name: "dppiparml", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "dppi4", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "dppi4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "dppuds", ty: super::Ty::Struct(639), flags: 0x4912, ver: 0 },
    Field { name: "dpprnuds", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "dppoparm", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "dppoparml", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "dppo4", ty: super::Ty::Ub4, flags: 0x4912, ver: 0 },
    Field { name: "dppo4l", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piedpls` - argument block of function 129 (`ODPLS`).
pub static OP_129: &[Field] = &[
    Field { name: "dplscsr", ty: super::Ty::Sword, flags: 0x0001, ver: 0 },
    Field { name: "dplsbuf", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "dplsbfl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "dplsvrsn", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "dplsi4", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "dplsi4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "dplso4", ty: super::Ty::Ub4, flags: 0x4912, ver: 0 },
    Field { name: "dplso4l", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piedpmop` - argument block of function 130 (`ODPMOP`).
pub static OP_130: &[Field] = &[
    Field { name: "dpmopopc", ty: super::Ty::Ub4, flags: 0x0409, ver: 0 },
    Field { name: "dpmopcsr", ty: super::Ty::Sword, flags: 0x0101, ver: 0 },
    Field { name: "dpmopi4", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "dpmopi4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "dpmopo4", ty: super::Ty::Ub4, flags: 0x4912, ver: 0 },
    Field { name: "dpmopo4l", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piecid` - argument block of function 135 (`OSCID`).
pub static OP_135: &[Field] = &[
    Field { name: "cidnam", ty: super::Ty::Struct(431), flags: 0x0512, ver: 0 },
    Field { name: "cidser", ty: super::Ty::Struct(431), flags: 0x0912, ver: 0 },
    Field { name: "cidflag", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "cidcid", ty: super::Ty::Chr, flags: 0x0512, ver: 3 },
    Field { name: "cidcidl", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "cidmod", ty: super::Ty::Chr, flags: 0x0512, ver: 3 },
    Field { name: "cidmodl", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "cidact", ty: super::Ty::Chr, flags: 0x0512, ver: 3 },
    Field { name: "cidactl", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "cideci", ty: super::Ty::Chr, flags: 0x0512, ver: 3 },
    Field { name: "cidecil", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "cidcct", ty: super::Ty::Ub1, flags: 0x0500, ver: 3 },
    Field { name: "cidecs", ty: super::Ty::Ub2, flags: 0x0500, ver: 3 },
    Field { name: "cidcin", ty: super::Ty::Chr, flags: 0x0512, ver: 3 },
    Field { name: "cidcinl", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "cidkstk", ty: super::Ty::Ub1, flags: 0x0512, ver: 3 },
    Field { name: "cidlkstk", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "cidktgt", ty: super::Ty::Ub1, flags: 0x0512, ver: 3 },
    Field { name: "cidlktgt", ty: super::Ty::Ub4, flags: 0x0103, ver: 3 },
    Field { name: "ciddbop", ty: super::Ty::Chr, flags: 0x0512, ver: 7 },
    Field { name: "ciddbopl", ty: super::Ty::Ub4, flags: 0x0103, ver: 7 },
];

/// `piespfp` - argument block of function 138 (`OSPFPPUT`).
pub static OP_138: &[Field] = &[
    Field { name: "spfpmsg", ty: super::Ty::Chr, flags: 0x0812, ver: 0 },
    Field { name: "spfpbfl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "spfprtl", ty: super::Ty::Ub2, flags: 0x0816, ver: 0 },
    Field { name: "spfperc", ty: super::Ty::Sword, flags: 0x0812, ver: 0 },
    Field { name: "spfpflg", ty: super::Ty::Sword, flags: 0x010a, ver: 0 },
    Field { name: "spfpext", ty: super::Ty::Struct(431), flags: 0x0512, ver: 0 },
    Field { name: "spfpexc", ty: super::Ty::Sword, flags: 0x0503, ver: 0 },
    Field { name: "spfpextb", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "spfpexcb", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piekpfc` - argument block of function 139.
pub static OP_139: &[Field] = &[
    Field { name: "kpfcflgi", ty: super::Ty::Ub4, flags: 0x0409, ver: 0 },
    Field { name: "kpfcver", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "kpfcverl", ty: super::Ty::Sword, flags: 0x0503, ver: 0 },
    Field { name: "kpfcnbuf", ty: super::Ty::Ub4, flags: 0x0509, ver: 0 },
    Field { name: "kpfcbufsz", ty: super::Ty::Ub4, flags: 0x0509, ver: 0 },
    Field { name: "kpfcbidi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "kpfcbidil", ty: super::Ty::Ub1, flags: 0x0503, ver: 0 },
    Field { name: "kpfcbido", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "kpfcbidol", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kpfcbidrl", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
    Field { name: "kpfcflgo", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
];

/// `piedpuls` - argument block of function 144 (`ODPULS`).
pub static OP_144: &[Field] = &[
    Field { name: "dpulscsr", ty: super::Ty::Sword, flags: 0x0001, ver: 0 },
    Field { name: "dpulsvrsn", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "dpulsi4", ty: super::Ty::Ub4, flags: 0x0512, ver: 0 },
    Field { name: "dpulsi4l", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "dpulsbuf", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "dpulsbfl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "dpulsbfu", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
    Field { name: "dpulsmor", ty: super::Ty::Ub1, flags: 0x0812, ver: 0 },
    Field { name: "dpulsrct", ty: super::Ty::Ub4, flags: 0x0812, ver: 0 },
    Field { name: "dpulsgoff", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "dpulsgofl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "dpulsoparm", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "dpulsoparml", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "dpulso4", ty: super::Ty::Ub4, flags: 0x4912, ver: 0 },
    Field { name: "dpulso4l", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `pieaqxa` - argument block of function 145 (`OAQXQ`).
pub static OP_145: &[Field] = &[
    Field { name: "aqxaqi", ty: super::Ty::Struct(344), flags: 0x0512, ver: 0 },
    Field { name: "aqxaqil", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqxrflg", ty: super::Ty::Ub4, flags: 0x0509, ver: 0 },
    Field { name: "aqxaqo", ty: super::Ty::Struct(496), flags: 0x4912, ver: 0 },
    Field { name: "aqxaqol", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
    Field { name: "aqxaqopt", ty: super::Ty::Sword, flags: 0x0509, ver: 0 },
    Field { name: "aqxiters", ty: super::Ty::Ub4, flags: 0x0d12, ver: 0 },
    Field { name: "aqxshr", ty: super::Ty::Ub4, flags: 0x0509, ver: 16 },
];

/// `pietsm` - argument block of function 148.
pub static OP_148: &[Field] = &[
    Field { name: "tsmdbn", ty: super::Ty::Chr, flags: 0x0d12, ver: 0 },
    Field { name: "tsmdbl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "tsmseq", ty: super::Ty::Ub4, flags: 0x0500, ver: 0 },
    Field { name: "tsmopt", ty: super::Ty::Ub4, flags: 0x0d00, ver: 0 },
];

/// `pietsm` - argument block of function 150.
pub static OP_150: &[Field] = &[
    Field { name: "tsmdbn", ty: super::Ty::Chr, flags: 0x0d12, ver: 0 },
    Field { name: "tsmdbl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "tsmseq", ty: super::Ty::Ub4, flags: 0x0500, ver: 0 },
    Field { name: "tsmopt", ty: super::Ty::Ub4, flags: 0x0d00, ver: 0 },
];

/// `pietsm` - argument block of function 151.
pub static OP_151: &[Field] = &[
    Field { name: "tsmdbn", ty: super::Ty::Chr, flags: 0x0d12, ver: 0 },
    Field { name: "tsmdbl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "tsmseq", ty: super::Ty::Ub4, flags: 0x0500, ver: 0 },
    Field { name: "tsmopt", ty: super::Ty::Ub4, flags: 0x0d00, ver: 0 },
];

/// `piescs` - argument block of function 152 (`OSCS`).
pub static OP_152: &[Field] = &[
    Field { name: "scsschema", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "scsschemal", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
];

/// `piekva` - argument block of function 154 (`OKEYVAL`).
pub static OP_154: &[Field] = &[
    Field { name: "kvansp", ty: super::Ty::Chr, flags: 0x0412, ver: 0 },
    Field { name: "kvanspl", ty: super::Ty::Ub4, flags: 0x0403, ver: 0 },
    Field { name: "kvaivl", ty: super::Ty::Struct(407), flags: 0x0512, ver: 0 },
    Field { name: "kvaivn", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "kvanfl", ty: super::Ty::Ub2, flags: 0x0400, ver: 0 },
    Field { name: "kvanxt", ty: super::Ty::Ub1, flags: 0x0112, ver: 0 },
];

/// `pieknlpis` - argument block of function 159 (`OSCCA`).
pub static OP_159: &[Field] = &[
    Field { name: "knlpisstrmnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "knlpisstrmnml", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "knlpisqowner", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "knlpisqownerl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "knlpisqname", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "knlpisqnamel", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "knlpisops", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlpisflgs", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlpistrc", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlpisappnm", ty: super::Ty::Chr, flags: 0x0912, ver: 0 },
    Field { name: "knlpisappnmal", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "knlpisappnml", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "knlpisoldscn", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "knlpisoldscnal", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "knlpisoldscnl", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
    Field { name: "knlpiscsid", ty: super::Ty::Ub2, flags: 0x0d12, ver: 0 },
    Field { name: "knlpisncsid", ty: super::Ty::Ub2, flags: 0x0d12, ver: 0 },
    Field { name: "knlpissplwmscn", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "knlpissplwmscnal", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "knlpissplwmscnl", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
    Field { name: "knlpisoldtime", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "knlpisspltime", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "knlpisdbname", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "knlpisdbnamel", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "knlpis_proc_pos", ty: super::Ty::Ub1, flags: 0x0912, ver: 6 },
    Field { name: "knlpis_proc_posal", ty: super::Ty::Ub4, flags: 0x0103, ver: 6 },
    Field { name: "knlpis_proc_posl", ty: super::Ty::Ub2, flags: 0x0916, ver: 6 },
    Field { name: "knlpis_maxenq_pos", ty: super::Ty::Ub1, flags: 0x0912, ver: 6 },
    Field { name: "knlpis_maxenq_posal", ty: super::Ty::Ub4, flags: 0x0103, ver: 6 },
    Field { name: "knlpis_maxenq_posl", ty: super::Ty::Ub2, flags: 0x0916, ver: 6 },
    Field { name: "knlpismaxcchsz", ty: super::Ty::Ub4, flags: 0x0000, ver: 6 },
    Field { name: "knlpissvrtrace", ty: super::Ty::Ub4, flags: 0x0912, ver: 6 },
    Field { name: "knlpis_rcv_flgs", ty: super::Ty::Ub4, flags: 0x0912, ver: 6 },
    Field { name: "knlpis_apply_objno", ty: super::Ty::Ub4, flags: 0x0912, ver: 6 },
    Field { name: "knlpis_xin_svrnm", ty: super::Ty::Chr, flags: 0x0512, ver: 6 },
    Field { name: "knlpis_xin_svrnml", ty: super::Ty::Ub4, flags: 0x0503, ver: 6 },
];

/// `pieaqr` - argument block of function 160 (`OAQRPLY`).
pub static OP_160: &[Field] = &[
    Field { name: "aqrqnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqrqnl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqrsnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqrsnml", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqrsaddr", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqrsaddrl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqrsprot", ty: super::Ty::Ub1, flags: 0x0100, ver: 0 },
    Field { name: "aqrattr", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "aqrcor", ty: super::Ty::Chr, flags: 0x0912, ver: 0 },
    Field { name: "aqrcorl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqrcorrl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "aqrop", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
];

/// `piesscr` - argument block of function 161.
pub static OP_161: &[Field] = &[
    Field { name: "sscrmode", ty: super::Ty::Ub4, flags: 0x0500, ver: 0 },
    Field { name: "sscrloc", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "sscrlocl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "sscrdir", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "sscrdirl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
];

/// `piesessget` - argument block of function 162 (`OSESSGET`).
pub static OP_162: &[Field] = &[
    Field { name: "sessgetokv", ty: super::Ty::Struct(431), flags: 0x4912, ver: 0 },
    Field { name: "sessgetokvn", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "sessgetflags", ty: super::Ty::Ub4, flags: 0x0812, ver: 0 },
    Field { name: "sessgetiflags", ty: super::Ty::Ub2, flags: 0x0500, ver: 8 },
    Field { name: "sessgetrettag", ty: super::Ty::Ub1, flags: 0x4912, ver: 8 },
    Field { name: "sessgetrettaglen", ty: super::Ty::Ub2, flags: 0x0916, ver: 8 },
];

/// `piesessrls` - argument block of function 163 (`OSESSRLS`).
pub static OP_163: &[Field] = &[
    Field { name: "sessrlstag", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "sessrlstaglen", ty: super::Ty::Sword, flags: 0x0004, ver: 0 },
    Field { name: "sessrlsmode", ty: super::Ty::Ub4, flags: 0x0500, ver: 0 },
];

/// `piekecpp` - argument block of function 170 (`OKECPP`).
pub static OP_170: &[Field] = &[
    Field { name: "kecppsch", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "kecppshl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "kecpppkg", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "kecpppkl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "kecppprc", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "kecppprl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "kecpptsp", ty: super::Ty::Raw, flags: 0x0512, ver: 0 },
    Field { name: "kecpptsl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "kecpparg", ty: super::Ty::Struct(581), flags: 0x0512, ver: 0 },
    Field { name: "kecppnar", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "kecppuep", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "kecppflg", ty: super::Ty::Ub1, flags: 0x0500, ver: 0 },
    Field { name: "kecppret", ty: super::Ty::Ub1, flags: 0x0500, ver: 0 },
];

/// `pieknlttcxa` - argument block of function 171 (`OSXAPP`).
pub static OP_171: &[Field] = &[
    Field { name: "knlttcxa_strmnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "knlttcxa_strmnml", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "knlttcxa_ops", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlttcxa_flgs", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlttcxa_trc", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlttcxa_csid", ty: super::Ty::Ub2, flags: 0x0d12, ver: 0 },
    Field { name: "knlttcxa_ncsid", ty: super::Ty::Ub2, flags: 0x0d12, ver: 0 },
    Field { name: "knlttcxa_clnt_pos", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "knlttcxa_clnt_posl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "knlttcxa_ack_intvl", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlttcxa_idle_tmout", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "knlttcxa_svr_trace", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "knlttcxa_svrlwm_pos", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "knlttcxa_svrlwm_posal", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "knlttcxa_svrlwm_posl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "knlttcxa_svr_flgs", ty: super::Ty::Ub4, flags: 0x0912, ver: 0 },
    Field { name: "knlttcxa_old_scn", ty: super::Ty::Ub1, flags: 0x0d12, ver: 0 },
    Field { name: "knlttcxa_old_scnal", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "knlttcxa_old_scnl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
];

/// `piekpdssSessionStateOps` - argument block of function 176 (`OSESSSTATE`).
pub static OP_176: &[Field] = &[
    Field { name: "flags", ty: super::Ty::Ub8, flags: 0x0500, ver: 0 },
];

/// `piekpdxcAppContReplay` - argument block of function 177 (`OAPPCONTREPLAY`).
pub static OP_177: &[Field] = &[
    Field { name: "replayCtxts", ty: super::Ty::Struct(613), flags: 0x0512, ver: 0 },
    Field { name: "nReplayCtxts", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
    Field { name: "flags", ty: super::Ty::Ub4, flags: 0x0500, ver: 0 },
];

/// `pieaqenq` - argument block of function 184 (`OAQENQ`).
pub static OP_184: &[Field] = &[
    Field { name: "aqenqqnm", ty: super::Ty::Chr, flags: 0x0412, ver: 0 },
    Field { name: "aqenqqnml", ty: super::Ty::Sword, flags: 0x0403, ver: 0 },
    Field { name: "aqenqmsgprop", ty: super::Ty::Struct(462), flags: 0x0500, ver: 0 },
    Field { name: "aqenqopts", ty: super::Ty::Sword, flags: 0x0509, ver: 0 },
    Field { name: "aqenqjmsprop", ty: super::Ty::Struct(628), flags: 0x0500, ver: 0 },
    Field { name: "aqenqtoid", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqenqtoidl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqenqver", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "aqepay", ty: super::Ty::Struct(74), flags: 0x0512, ver: 0 },
    Field { name: "aqenqraw", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqenqrawl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "aqenqflg", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqenqmsgid", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "aqenqmsgidl", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqenqepayjson", ty: super::Ty::Struct(119), flags: 0x0512, ver: 14 },
];

/// `pieaqdeq` - argument block of function 185 (`OAQDEQ`).
pub static OP_185: &[Field] = &[
    Field { name: "aqdeqqnm", ty: super::Ty::Chr, flags: 0x0412, ver: 0 },
    Field { name: "aqdeqqnml", ty: super::Ty::Sword, flags: 0x0403, ver: 0 },
    Field { name: "aqdeqcnm", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqdeqcnml", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqdeqsmi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqdeqsmil", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqdeqcor", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqdeqcorl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqdeqopts", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "aqdeqwait", ty: super::Ty::Sb4, flags: 0x0109, ver: 0 },
    Field { name: "aqdeqcnd", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "aqdeqcndl", ty: super::Ty::Sword, flags: 0x0104, ver: 0 },
    Field { name: "aqdeqtoi", ty: super::Ty::Ub1, flags: 0x0512, ver: 0 },
    Field { name: "aqdeqtoil", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqdeqver", ty: super::Ty::Ub2, flags: 0x0500, ver: 0 },
    Field { name: "aqdeqmp", ty: super::Ty::Struct(462), flags: 0x4912, ver: 0 },
    Field { name: "aqdeqmpl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "aqdeqpay", ty: super::Ty::Struct(74), flags: 0x0912, ver: 0 },
    Field { name: "aqdeqmsi", ty: super::Ty::Ub1, flags: 0x0912, ver: 0 },
    Field { name: "aqdeqmsil", ty: super::Ty::Sword, flags: 0x0103, ver: 0 },
    Field { name: "aqdeqflg", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
    Field { name: "aqdeqrpay", ty: super::Ty::Ub1, flags: 0x4912, ver: 0 },
    Field { name: "aqdeqrpayl", ty: super::Ty::Ub4, flags: 0x0916, ver: 0 },
    Field { name: "aqdeqjmsprop", ty: super::Ty::Struct(628), flags: 0x4912, ver: 0 },
    Field { name: "aqdeqjmspropl", ty: super::Ty::Ub2, flags: 0x0916, ver: 0 },
    Field { name: "aqdeqpayjson", ty: super::Ty::Struct(119), flags: 0x0912, ver: 14 },
    Field { name: "aqdeqshr", ty: super::Ty::Ub4, flags: 0x0509, ver: 16 },
];

/// `piekpdnrdeq` - argument block of function 186 (`OAQEMNDEQ`).
pub static OP_186: &[Field] = &[
    Field { name: "kpdnrdeqcid", ty: super::Ty::Chr, flags: 0x0412, ver: 0 },
    Field { name: "kpdnrdeqcidl", ty: super::Ty::Sword, flags: 0x0403, ver: 0 },
    Field { name: "kpdnrdeqop", ty: super::Ty::Ub1, flags: 0x0400, ver: 0 },
    Field { name: "kpdnrdeqack", ty: super::Ty::Struct(630), flags: 0x0412, ver: 0 },
    Field { name: "kpdnrdeqackl", ty: super::Ty::Ub4, flags: 0x0503, ver: 0 },
];

/// `piekpdxshChunkCtl` - argument block of function 189 (`OCHUNKCTL`).
pub static OP_189: &[Field] = &[
    Field { name: "type", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "fn", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "fnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "dfn", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "dfnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "flags", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "chunk", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
];

/// `piekpdxshChunkInfo` - argument block of function 190 (`OCHUNKINFO`).
pub static OP_190: &[Field] = &[
    Field { name: "key", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "keyl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "chunkName", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "chunkNamel", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "sgKey", ty: super::Ty::Chr, flags: 0x0512, ver: 0 },
    Field { name: "sgKeyl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "flags", ty: super::Ty::Ub4, flags: 0x0109, ver: 0 },
];

/// `piekpdxft` - argument block of function 191 (`OCLFEATURES`).
pub static OP_191: &[Field] = &[
    Field { name: "kpdxftval", ty: super::Ty::Chr, flags: 0x0412, ver: 0 },
    Field { name: "kpdxftvall", ty: super::Ty::Ub4, flags: 0x0403, ver: 0 },
    Field { name: "kpdxftflg", ty: super::Ty::Ub8, flags: 0x0500, ver: 0 },
];

/// `pieaqi` - nested structure 344.
pub static T_344: &[Field] = &[
    Field { name: "aqiqnm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqiqnl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqimpr", ty: super::Ty::Struct(462), flags: 0x0000, ver: 0 },
    Field { name: "aqirec", ty: super::Ty::Struct(431), flags: 0x4000, ver: 0 },
    Field { name: "aqirel", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqicnm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqicnl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqimod", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqinav", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqivis", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqiwai", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqismi", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqisml", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqicor", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqicol", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqicnd", ty: super::Ty::Chr, flags: 0x4000, ver: 1 },
    Field { name: "aqicdl", ty: super::Ty::Sword, flags: 0x0003, ver: 1 },
    Field { name: "aqiext", ty: super::Ty::Struct(431), flags: 0x4000, ver: 1 },
    Field { name: "aqiexl", ty: super::Ty::Sword, flags: 0x0003, ver: 1 },
    Field { name: "aqirmi", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqirml", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqiseq", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqitoi", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqitol", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqiver", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "aqipay", ty: super::Ty::Struct(74), flags: 0x4000, ver: 0 },
    Field { name: "aqipal", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqiraw", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqiral", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "aqiarl", ty: super::Ty::Ub4, flags: 0x0009, ver: 0 },
    Field { name: "aqiflg", ty: super::Ty::Ub4, flags: 0x0009, ver: 0 },
    Field { name: "aqiex2", ty: super::Ty::Struct(431), flags: 0x4000, ver: 0 },
    Field { name: "aqie2l", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqissn", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqilss", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
];

/// `piekval` - nested structure 407.
pub static T_407: &[Field] = &[
    Field { name: "kvalky", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kvalkyl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "kvalvl", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kvalvll", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "kvalflg", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
];

/// `piedsyl` - nested structure 417.
pub static T_417: &[Field] = &[
    Field { name: "type_kpcdsl", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "array_kpcdsl", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "num_kpcdsl", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
];

/// `piedsyp` - nested structure 420.
pub static T_420: &[Field] = &[
    Field { name: "name_kpcdsp", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "namel_kpcdsp", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "ovl_kpcdsp", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "arglist_kpcdsp", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "arglistl_kpcdsp", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
];

/// `piedsyf` - nested structure 421.
pub static T_421: &[Field] = &[
    Field { name: "name_kpcdsf", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "namel_kpcdsf", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "ovl_kpcdsf", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "arglist_kpcdsf", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "arglistl_kpcdsf", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
];

/// `piedsyk` - nested structure 422.
pub static T_422: &[Field] = &[
    Field { name: "subprgs_kpcdsk", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "subprgl_kpcdsk", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "types_kpcdsk", ty: super::Ty::Struct(458), flags: 0x4000, ver: 7 },
    Field { name: "typesl_kpcdsk", ty: super::Ty::Ub2, flags: 0x0003, ver: 7 },
];

/// `piedsyy` - nested structure 423.
pub static T_423: &[Field] = &[
    Field { name: "objid_kpcdsy", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "schnm_kpcdsy", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "schnml_kpcdsy", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "name_kpcdsy", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "namel_kpcdsy", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "link_kpcdsy", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "linkl_kpcdsy", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
];

/// `piedsyq` - nested structure 424.
pub static T_424: &[Field] = &[
    Field { name: "objid_kpcdsq", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "min_kpcdsq", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "minl_kpcdsq", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "max_kpcdsq", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "maxl_kpcdsq", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "incr_kpcdsq", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "incrl_kpcdsq", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "cache_kpcdsq", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "cachel_kpcdsq", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "order_kpcdsq", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "hwm_kpcdsq", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "hwml_kpcdsq", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
];

/// `piedsyc` - nested structure 425.
pub static T_425: &[Field] = &[
    Field { name: "size_kpcdsc", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "dty_kpcdsc", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "name_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "namel_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "precision_kpcdsc", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "scale_kpcdsc", ty: super::Ty::Sb1, flags: 0x0000, ver: 0 },
    Field { name: "isnull_kpcdsc", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "typsch_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typschl_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typnm_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typnml_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "ref_kpcdsc", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "refl_kpcdsc", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "charsetid_kpcdsc", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "charsetform_kpcdsc", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "xschnm_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xschnml_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xelenm_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xelenml_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xsqlsch_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xsqlschl_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xsqlnm_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xsqlnml_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "flags_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 3 },
    Field { name: "binxml_kpcdsc", ty: super::Ty::Ub1, flags: 0x0000, ver: 5 },
    Field { name: "dim_name_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 8 },
    Field { name: "dim_namel_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 8 },
    Field { name: "hr_name_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 8 },
    Field { name: "hr_namel_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 8 },
    Field { name: "role_kpcdsc", ty: super::Ty::Chr, flags: 0x4000, ver: 8 },
    Field { name: "rolel_kpcdsc", ty: super::Ty::Ub2, flags: 0x0003, ver: 8 },
    Field { name: "xmlprops_kpcdsc", ty: super::Ty::Ub4, flags: 0x0000, ver: 14 },
];

/// `piedsya` - nested structure 426.
pub static T_426: &[Field] = &[
    Field { name: "pos_kpcdsa", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "size_kpcdsa", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "dty_kpcdsa", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "name_kpcdsa", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "namel_kpcdsa", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "precision_kpcdsa", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "scale_kpcdsa", ty: super::Ty::Sb1, flags: 0x0000, ver: 0 },
    Field { name: "level_kpcdsa", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "radix_kpcdsa", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "iomode_kpcdsa", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "isnull_kpcdsa", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "def_kpcdsa", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "charsetid_kpcdsa", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "charsetform_kpcdsa", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "typsch_kpcdsa", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typschl_kpcdsa", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typnm_kpcdsa", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typnml_kpcdsa", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typsubn_kpcdsa", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typsubnl_kpcdsa", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "link_kpcdsa", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "linkl_kpcdsa", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "ref_kpcdsa", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "refl_kpcdsa", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "arglist_kpcdsa", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "arglistl_kpcdsa", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
];

/// `piedsyty` - nested structure 429.
pub static T_429: &[Field] = &[
    Field { name: "objid_kpcdsty", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "ref_kpcdsty", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "refl_kpcdsty", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "attr_kpcdsty", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "attrnl_kpcdsty", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "num_attr_kpcdsty", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "meth_kpcdsty", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "methnl_kpcdsty", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "num_meth_kpcdsty", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "map_kpcdsty", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "mapnl_kpcdsty", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "order_kpcdsty", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "ordernl_kpcdsty", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
];

/// `piekv` - nested structure 431.
pub static T_431: &[Field] = &[
    Field { name: "kpdkvcv", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kpdkvcl", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "kpdkvbv", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "kpdkvbl", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "kpdkvk", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
];

/// `piekpdnr` - nested structure 455.
pub static T_455: &[Field] = &[
    Field { name: "kpdnrns", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "kpdnrnm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kpdnrnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "kpdnrcx", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "kpdnrcl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "kpdnrty", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "kpdnrqos", ty: super::Ty::Ub4, flags: 0x0000, ver: 4 },
    Field { name: "kpdnrpaycb", ty: super::Ty::Chr, flags: 0x4000, ver: 4 },
    Field { name: "kpdnrpaycbl", ty: super::Ty::Ub2, flags: 0x0003, ver: 4 },
    Field { name: "kpdnrtmout", ty: super::Ty::Ub4, flags: 0x0000, ver: 4 },
    Field { name: "kpdnrnse", ty: super::Ty::Struct(0), flags: 0x0000, ver: 4 },
    Field { name: "kpdnrgrpcla", ty: super::Ty::Ub1, flags: 0x0000, ver: 5 },
    Field { name: "kpdnrgrpval", ty: super::Ty::Ub4, flags: 0x0000, ver: 5 },
    Field { name: "kpdnrgrptyp", ty: super::Ty::Ub1, flags: 0x0000, ver: 5 },
    Field { name: "kpdnrgrpstatim", ty: super::Ty::Struct(181), flags: 0x4000, ver: 5 },
    Field { name: "kpdnrgrprepcnt", ty: super::Ty::Sb4, flags: 0x0000, ver: 5 },
    Field { name: "kpdnrregid", ty: super::Ty::Ub8, flags: 0x0000, ver: 5 },
];

/// `piedsyd` - nested structure 456.
pub static T_456: &[Field] = &[
    Field { name: "csid_kpcdsd", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "ncsid_kpcdsd", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "ver_kpcdsd", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "verl_kpcdsd", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "sch_kpcdsd", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "schl_kpcdsd", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "procl_kpcdsd", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "coll_kpcdsd", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "ccb_kpcdsd", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "catl_kpcdsd", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "cloc_kpcdsd", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "savp_kpcdsd", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "nowt_kpcdsd", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "addl_kpcdsd", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "lmode_kpcdsd", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
];

/// `piedsys` - nested structure 457.
pub static T_457: &[Field] = &[
    Field { name: "obj_kpcdss", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "objl_kpcdss", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
];

/// `piedsyr` - nested structure 458.
pub static T_458: &[Field] = &[
    Field { name: "header_kpcds", ty: super::Ty::Struct(459), flags: 0x4000, ver: 0 },
    Field { name: "headerl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "env_kpcds", ty: super::Ty::Ub4, flags: 0x4000, ver: 0 },
    Field { name: "envl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "con_kpcds", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "list_kpcds", ty: super::Ty::Struct(417), flags: 0x4000, ver: 0 },
    Field { name: "listl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "table_kpcds", ty: super::Ty::Struct(460), flags: 0x4000, ver: 0 },
    Field { name: "tablel_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "view_kpcds", ty: super::Ty::Struct(461), flags: 0x4000, ver: 0 },
    Field { name: "viewl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "proc_kpcds", ty: super::Ty::Struct(420), flags: 0x4000, ver: 0 },
    Field { name: "procl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "func_kpcds", ty: super::Ty::Struct(421), flags: 0x4000, ver: 0 },
    Field { name: "funcl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "pkg_kpcds", ty: super::Ty::Struct(422), flags: 0x4000, ver: 0 },
    Field { name: "pkgl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "synonym_kpcds", ty: super::Ty::Struct(423), flags: 0x4000, ver: 0 },
    Field { name: "synl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "column_kpcds", ty: super::Ty::Struct(425), flags: 0x4000, ver: 0 },
    Field { name: "coll_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "argument_kpcds", ty: super::Ty::Struct(426), flags: 0x4000, ver: 0 },
    Field { name: "argl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "seq_kpcds", ty: super::Ty::Struct(424), flags: 0x4000, ver: 0 },
    Field { name: "seql_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "type_kpcds", ty: super::Ty::Struct(429), flags: 0x4000, ver: 0 },
    Field { name: "typel_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "schema_kpcds", ty: super::Ty::Struct(457), flags: 0x4000, ver: 0 },
    Field { name: "schemal_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "database_kpcds", ty: super::Ty::Struct(456), flags: 0x4000, ver: 0 },
    Field { name: "databasel_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "rule_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 3 },
    Field { name: "rulel_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 3 },
    Field { name: "rs_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 3 },
    Field { name: "rsl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 3 },
    Field { name: "ec_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 3 },
    Field { name: "ecl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 3 },
    Field { name: "ta_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 3 },
    Field { name: "tal_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 3 },
    Field { name: "vt_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 3 },
    Field { name: "vtl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 3 },
    Field { name: "nv_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 3 },
    Field { name: "nvl_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 3 },
    Field { name: "hier_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 8 },
    Field { name: "hier_len_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 8 },
    Field { name: "hr_cube_kpcds", ty: super::Ty::Struct(0), flags: 0x4000, ver: 8 },
    Field { name: "hr_cube_len_kpcds", ty: super::Ty::Ub1, flags: 0x0003, ver: 8 },
];

/// `piedsyh` - nested structure 459.
pub static T_459: &[Field] = &[
    Field { name: "type_kpcdsh", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "time_kpcdsh", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "timel_kpcdsh", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "flag_kpcdsh", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "schema_kpcdsh", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "schemal_kpcdsh", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "name_kpcdsh", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "namel_kpcdsh", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "id_kpcdsh", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
];

/// `piedsyt` - nested structure 460.
pub static T_460: &[Field] = &[
    Field { name: "objid_kpcdst", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "ref_kpcdst", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "refl_kpcdst", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "collst_kpcdst", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "collstl_kpcdst", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "num_cols_kpcdst", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "tsn_kpcdst", ty: super::Ty::Sword, flags: 0x0000, ver: 0 },
    Field { name: "rdba_kpcdst", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "clustered_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "partitioned_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "index_only_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "temp_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "duration_kpcdst", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "typsch_kpcdst", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typschl_kpcdst", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typnm_kpcdst", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typnml_kpcdst", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typed_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "xschnm_kpcdst", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xschnml_kpcdst", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xelenm_kpcdst", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xelenml_kpcdst", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xsqlsch_kpcdst", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xsqlschl_kpcdst", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xsqlnm_kpcdst", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xsqlnml_kpcdst", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "external_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 3 },
    Field { name: "flags_kpcdst", ty: super::Ty::Ub4, flags: 0x0003, ver: 3 },
    Field { name: "tabenc_kpcdst", ty: super::Ty::Struct(539), flags: 0x4000, ver: 4 },
    Field { name: "tabencl_kpcdst", ty: super::Ty::Ub1, flags: 0x0003, ver: 4 },
    Field { name: "binxml_kpcdst", ty: super::Ty::Ub1, flags: 0x0000, ver: 5 },
    Field { name: "xmlprops_kpcdst", ty: super::Ty::Ub4, flags: 0x0000, ver: 14 },
];

/// `piedsyv` - nested structure 461.
pub static T_461: &[Field] = &[
    Field { name: "objid_kpcdsv", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "ref_kpcdsv", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "refl_kpcdsv", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "collst_kpcdsv", ty: super::Ty::Struct(458), flags: 0x4000, ver: 0 },
    Field { name: "collstl_kpcdsv", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "num_cols_kpcdsv", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "typsch_kpcdsv", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typschl_kpcdsv", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typnm_kpcdsv", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "typnml_kpcdsv", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "typed_kpcdsv", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "xschnm_kpcdsv", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xschnml_kpcdsv", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xelenm_kpcdsv", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xelenml_kpcdsv", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xsqlsch_kpcdsv", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xsqlschl_kpcdsv", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "xsqlnm_kpcdsv", ty: super::Ty::Chr, flags: 0x4000, ver: 2 },
    Field { name: "xsqlnml_kpcdsv", ty: super::Ty::Ub2, flags: 0x0003, ver: 2 },
    Field { name: "binxml_kpcdsv", ty: super::Ty::Ub1, flags: 0x0000, ver: 5 },
    Field { name: "xmlprops_kpcdsv", ty: super::Ty::Ub4, flags: 0x0000, ver: 14 },
];

/// `pieaqm` - nested structure 462.
pub static T_462: &[Field] = &[
    Field { name: "aqmpri", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqmdel", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqmexp", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqmcor", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqmcol", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqmatt", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqmeqn", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqmeql", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqmsta", ty: super::Ty::Sb4, flags: 0x0009, ver: 0 },
    Field { name: "aqmeqt", ty: super::Ty::Raw, flags: 0x4000, ver: 0 },
    Field { name: "aqmetl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqmeti", ty: super::Ty::Chr, flags: 0x4000, ver: 3 },
    Field { name: "aqmetil", ty: super::Ty::Sword, flags: 0x0003, ver: 3 },
    Field { name: "aqmext", ty: super::Ty::Struct(431), flags: 0x4000, ver: 0 },
    Field { name: "aqmexl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqmupr", ty: super::Ty::Struct(74), flags: 0x4000, ver: 3 },
    Field { name: "aqmupl", ty: super::Ty::Sword, flags: 0x0003, ver: 3 },
    Field { name: "aqmcsn", ty: super::Ty::Ub4, flags: 0x0009, ver: 3 },
    Field { name: "aqmdsn", ty: super::Ty::Ub4, flags: 0x0009, ver: 3 },
    Field { name: "aqmflg", ty: super::Ty::Ub4, flags: 0x0009, ver: 4 },
    Field { name: "aqmshr", ty: super::Ty::Ub4, flags: 0x0009, ver: 16 },
];

/// `pieaqo` - nested structure 496.
pub static T_496: &[Field] = &[
    Field { name: "aqompr", ty: super::Ty::Struct(462), flags: 0x4000, ver: 0 },
    Field { name: "aqompl", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "aqorec", ty: super::Ty::Struct(431), flags: 0x4000, ver: 0 },
    Field { name: "aqorel", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "aqopay", ty: super::Ty::Struct(74), flags: 0x4000, ver: 0 },
    Field { name: "aqopll", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "aqomsi", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqomsl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqoext", ty: super::Ty::Struct(431), flags: 0x4000, ver: 0 },
    Field { name: "aqoexl", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
    Field { name: "aqoack", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "aqolac", ty: super::Ty::Ub2, flags: 0x0003, ver: 0 },
];

/// `piekpnns` - nested structure 535.
pub static T_535: &[Field] = &[
    Field { name: "kpnnsd", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "kpnnsu.cn_kpnnsu", ty: super::Ty::Struct(536), flags: 0x0000, ver: 4 },
];

/// `piekpncn` - nested structure 536.
pub static T_536: &[Field] = &[
    Field { name: "kpncnregid", ty: super::Ty::Ub4, flags: 0x0000, ver: 4 },
];

/// `piekze` - nested structure 539.
pub static T_539: &[Field] = &[
    Field { name: "kztenflg", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "kztenaln", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "kztenalb", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kztenall", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "kztenhsn", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
    Field { name: "kztenhsb", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kztenhsl", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
];

/// `piekecpa` - nested structure 581.
pub static T_581: &[Field] = &[
    Field { name: "kecpapos", ty: super::Ty::Ub2, flags: 0x0100, ver: 0 },
    Field { name: "kecpadty", ty: super::Ty::Ub2, flags: 0x0100, ver: 0 },
    Field { name: "kecpamod", ty: super::Ty::Ub2, flags: 0x0100, ver: 0 },
    Field { name: "kecpavnm", ty: super::Ty::Chr, flags: 0x4112, ver: 0 },
    Field { name: "kecpavnl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpasch", ty: super::Ty::Chr, flags: 0x4112, ver: 0 },
    Field { name: "kecpashl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpaobj", ty: super::Ty::Chr, flags: 0x4112, ver: 0 },
    Field { name: "kecpaobl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpatyn", ty: super::Ty::Chr, flags: 0x4112, ver: 0 },
    Field { name: "kecpatyl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpabfp", ty: super::Ty::Ub1, flags: 0x4112, ver: 0 },
    Field { name: "kecpaacl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpabmx", ty: super::Ty::Ub4, flags: 0x0100, ver: 0 },
    Field { name: "kecpatds", ty: super::Ty::Ub1, flags: 0x4112, ver: 0 },
    Field { name: "kecpatdl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpacds", ty: super::Ty::Sb4, flags: 0x4112, ver: 0 },
    Field { name: "kecpacdl", ty: super::Ty::Ub4, flags: 0x0103, ver: 0 },
    Field { name: "kecpaflg", ty: super::Ty::Ub2, flags: 0x0100, ver: 0 },
    Field { name: "kecpannu", ty: super::Ty::Ub1, flags: 0x0100, ver: 0 },
    Field { name: "kecpacsf", ty: super::Ty::Ub1, flags: 0x0100, ver: 0 },
    Field { name: "kecpacsi", ty: super::Ty::Ub2, flags: 0x0100, ver: 0 },
];

/// `piekpngn` - nested structure 585.
pub static T_585: &[Field] = &[
    Field { name: "kpngnregid", ty: super::Ty::Ub8, flags: 0x0000, ver: 5 },
    Field { name: "kpngnnos", ty: super::Ty::Chr, flags: 0x4000, ver: 7 },
    Field { name: "kpngnnosl", ty: super::Ty::Sword, flags: 0x0003, ver: 7 },
];

/// `piekptUB1Array` - nested structure 613.
pub static T_613: &[Field] = &[
    Field { name: "bytes_kptUB1Array", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "len_kptUB1Array", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
];

/// `piekpdnrgnc` - nested structure 624.
pub static T_624: &[Field] = &[
    Field { name: "kpdnrgnclsn", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kpdnrgnclsnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
];

/// `piekpdnrri` - nested structure 625.
pub static T_625: &[Field] = &[
    Field { name: "kpdnrrinm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kpdnrrinml", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
];

/// `pieaqjms` - nested structure 628.
pub static T_628: &[Field] = &[
    Field { name: "aqjmshdrpcnt", ty: super::Ty::Ub4, flags: 0x0009, ver: 0 },
    Field { name: "aqjmshdrprop", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqjmslhdrprop", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqjmsusrprpcnt", ty: super::Ty::Ub4, flags: 0x0009, ver: 0 },
    Field { name: "aqjmsuserprop", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "aqjmsluserprop", ty: super::Ty::Sword, flags: 0x0003, ver: 0 },
    Field { name: "aqjmsflags", ty: super::Ty::Ub2, flags: 0x0008, ver: 0 },
];

/// `piekpdnrack` - nested structure 630.
pub static T_630: &[Field] = &[
    Field { name: "kpdnrackque", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "kpdnrackquel", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "kpdnrackregid", ty: super::Ty::Ub8, flags: 0x0000, ver: 0 },
    Field { name: "kpdnrackmid", ty: super::Ty::Ub1, flags: 0x4000, ver: 0 },
    Field { name: "kpdnrackmidl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
];

/// `pieuds` - nested structure 639.
pub static T_639: &[Field] = &[
    Field { name: "udsoac", ty: super::Ty::Oac, flags: 0x0000, ver: 0 },
    Field { name: "udsnul", ty: super::Ty::Ub1, flags: 0x0000, ver: 0 },
    Field { name: "udscnl", ty: super::Ty::Ub1, flags: 0x0003, ver: 0 },
    Field { name: "udscolnm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "udscolnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "udssnm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "udssnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "udstnm", ty: super::Ty::Chr, flags: 0x4000, ver: 0 },
    Field { name: "udstnl", ty: super::Ty::Ub4, flags: 0x0003, ver: 0 },
    Field { name: "udskpos", ty: super::Ty::Ub2, flags: 0x0000, ver: 0 },
    Field { name: "udsflg", ty: super::Ty::Ub4, flags: 0x0000, ver: 0 },
];

pub fn call(op: u8) -> Option<&'static [Field]> {
    Some(match op {
        8 => OP_8,
        43 => OP_43,
        59 => OP_59,
        67 => OP_67,
        92 => OP_92,
        94 => OP_94,
        96 => OP_96,
        98 => OP_98,
        103 => OP_103,
        104 => OP_104,
        105 => OP_105,
        115 => OP_115,
        118 => OP_118,
        119 => OP_119,
        120 => OP_120,
        121 => OP_121,
        122 => OP_122,
        125 => OP_125,
        126 => OP_126,
        127 => OP_127,
        128 => OP_128,
        129 => OP_129,
        130 => OP_130,
        135 => OP_135,
        138 => OP_138,
        139 => OP_139,
        144 => OP_144,
        145 => OP_145,
        148 => OP_148,
        150 => OP_150,
        151 => OP_151,
        152 => OP_152,
        154 => OP_154,
        159 => OP_159,
        160 => OP_160,
        161 => OP_161,
        162 => OP_162,
        163 => OP_163,
        170 => OP_170,
        171 => OP_171,
        176 => OP_176,
        177 => OP_177,
        184 => OP_184,
        185 => OP_185,
        186 => OP_186,
        189 => OP_189,
        190 => OP_190,
        191 => OP_191,
        _ => return None,
    })
}

pub fn structure(id: u16) -> Option<&'static [Field]> {
    Some(match id {
        344 => T_344,
        407 => T_407,
        417 => T_417,
        420 => T_420,
        421 => T_421,
        422 => T_422,
        423 => T_423,
        424 => T_424,
        425 => T_425,
        426 => T_426,
        429 => T_429,
        431 => T_431,
        455 => T_455,
        456 => T_456,
        457 => T_457,
        458 => T_458,
        459 => T_459,
        460 => T_460,
        461 => T_461,
        462 => T_462,
        496 => T_496,
        535 => T_535,
        536 => T_536,
        539 => T_539,
        581 => T_581,
        585 => T_585,
        613 => T_613,
        624 => T_624,
        625 => T_625,
        628 => T_628,
        630 => T_630,
        639 => T_639,
        _ => return None,
    })
}

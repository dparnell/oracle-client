//! Advanced Queuing. Needs the right to run DBMS_AQADM.
mod common;
use oraclient::aq::{Agent, DequeueOptions, EnqueueOptions, Message};
use oraclient::Result;

fn main() -> Result<()> {
    let c = common::connect()?;
    let _q = common::demo(
        &c,
        "begin dbms_aqadm.create_queue_table('ORACLIENT_DEMO_QT', 'RAW', sort_list => 'priority'); dbms_aqadm.create_queue('ORACLIENT_DEMO_Q', 'ORACLIENT_DEMO_QT'); dbms_aqadm.start_queue('ORACLIENT_DEMO_Q'); end;",
        "begin dbms_aqadm.drop_queue_table('ORACLIENT_DEMO_QT', force => true); end;",
    )?;
    let q = c.raw_queue("ORACLIENT_DEMO_Q");
    for (text, priority) in [("later", 5), ("urgent", 1)] {
        let mut m = Message::new(text.as_bytes());
        m.priority = priority;
        m.correlation = format!("demo-{priority}");
        q.enqueue(&m, &EnqueueOptions::default())?;
    }
    c.commit()?;
    let agent = Agent { address: "ORACLIENT_DEMO_Q".into(), ..Default::default() };
    println!("messages wait for {:?}", c.listen(&[agent], Some(1))?.map(|a| a.address));
    while let Some(m) = q.dequeue(&DequeueOptions::no_wait())? {
        println!("{} {}", m.correlation, String::from_utf8_lossy(m.raw().unwrap_or_default()));
    }
    c.commit()
}

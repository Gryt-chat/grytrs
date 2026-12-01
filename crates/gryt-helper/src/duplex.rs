use std::io::{self, Write};
use std::time::Duration;

pub trait Out: Write + Send {
    fn close(&mut self);
}

pub trait Duplex: Send {
    fn read_some(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<Option<usize>>;
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn writer(&self) -> io::Result<Box<dyn Out>>;
    fn shutdown(&mut self);
}

pub trait Claimed: Send + Sync {
    fn accept(&self) -> io::Result<Option<Box<dyn Duplex>>>;
    fn still_ours(&self) -> bool;
    fn release(&self);
}

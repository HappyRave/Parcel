use std::io::{self, Read};

/// A reader that reports the bytes read through it so far after each read.
pub struct Counted<'a, R> {
    inner: R,
    report: &'a dyn Fn(u64),
    done: u64,
}

impl<'a, R> Counted<'a, R> {
    pub fn new(inner: R, report: &'a dyn Fn(u64)) -> Self {
        Self {
            inner,
            report,
            done: 0,
        }
    }
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.done += n as u64;
        (self.report)(self.done);
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn reports_the_running_total() {
        let last = Cell::new(0);
        let report = |n| last.set(n);
        let mut reader = Counted::new(&[7u8; 10_000][..], &report);
        let mut buf = [0; 4096];
        assert_eq!(reader.read(&mut buf).unwrap(), 4096);
        assert_eq!(last.get(), 4096);
        io::copy(&mut reader, &mut io::sink()).unwrap();
        assert_eq!(last.get(), 10_000);
    }
}

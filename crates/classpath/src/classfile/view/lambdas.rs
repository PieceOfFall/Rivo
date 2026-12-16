//! JVMS 4.7.23. A LambdaMetafactory bootstrap identifies the implementation
//! handle of a lambda or method reference. No bootstrap is ever invoked.
use super::{Details, Reader};
use anyhow::{Result, ensure};

impl Details<'_> {
    pub(in crate::classfile) fn read_lambdas(&mut self, mut data: Reader<'_>) -> Result<()> {
        for _ in 0..data.short()? {
            let method = data.short()?;
            let count = data.short()?;
            let args = data.take(count * 2)?;
            self.lambda_handles.push(self.lambda_handle(method, args));
        }
        ensure!(data.0.is_empty(), "Invalid BootstrapMethods length");
        Ok(())
    }

    fn lambda_handle(&self, method: usize, args: &[u8]) -> Option<u16> {
        let bootstrap = self.pool.get(method)?;
        if bootstrap.tag != 15 || bootstrap.first != 6 || args.len() < 6 {
            return None;
        }
        let (owner, name, _) = self.method(bootstrap.second)?;
        if owner != "java/lang/invoke/LambdaMetafactory"
            || !matches!(name, "metafactory" | "altMetafactory")
        {
            return None;
        }
        let mut input = Reader(args);
        let sam = self.pool.get(input.short().ok()?)?;
        let action = input.short().ok()?;
        let ty = self.pool.get(input.short().ok()?)?;
        let handle = self.pool.get(action)?;
        if sam.tag != 16 || ty.tag != 16 || handle.tag != 15 || !matches!(handle.first, 5..=9) {
            return None;
        }
        Some(action as u16)
    }

    pub(crate) fn lambda_method(&self, site: u16) -> Option<(u16, bool)> {
        let entry = self.pool.get(site as usize)?;
        if entry.tag != 18 || self.pool.get(entry.second as usize)?.tag != 12 {
            return None;
        }
        let index = (*self.lambda_handles.get(entry.first as usize)?)?;
        let handle = self.pool.get(index as usize)?;
        Some((handle.second, matches!(handle.first, 7 | 8)))
    }
}

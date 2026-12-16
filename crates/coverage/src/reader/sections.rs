//! Version 1 .ic extensions. Branch shapes for lines with zero hits are
//! stored separately, indexed by class ID and ordered by source line.
use super::{Budget, Context, Report, Result, Stream, ensure};

#[derive(Clone, Default)]
pub(super) struct Unvisited {
    pub lines: usize,
    pub class: Option<usize>,
}

pub(super) fn read(
    stream: &mut Stream<'_>,
    pending: &mut [Option<Unvisited>],
    report: &mut Report,
    budget: &Budget,
) -> Result<()> {
    // Older agents ended after the class table.
    if stream.0.is_empty() {
        return Ok(());
    }
    ensure!(stream.int()? <= 1, "Unsupported coverage report version");
    let _metadata = stream.string()?;
    let sections = stream.int()?;
    ensure!(sections <= 1024, "Too many coverage sections");
    for _ in 0..sections {
        budget.check()?;
        let id = stream.int()?;
        let size = stream.int()? as usize;
        let version = stream.int()?;
        let mut data = Stream(stream.take(size)?);
        if id == 1 && version == 0 {
            uncovered(&mut data, pending, report, budget)?;
            ensure!(data.0.is_empty(), "Invalid uncovered branch section length");
        }
    }
    Ok(())
}

fn uncovered(
    data: &mut Stream<'_>,
    pending: &mut [Option<Unvisited>],
    report: &mut Report,
    budget: &Budget,
) -> Result<()> {
    loop {
        let id = data.int()?;
        if id == u32::MAX {
            return Ok(());
        }
        // Consume the shapes of unmapped classes as well. Only mapped
        // classes contribute to package and file statistics.
        let entry = pending
            .get_mut(id as usize)
            .and_then(Option::take)
            .context("Invalid or duplicate uncovered class reference")?;
        let mut missing = 0u64;
        for i in 0..entry.lines {
            if i % 4096 == 0 {
                budget.check()?;
            }
            missing += 2 * u64::from(data.int()?);
            for n in 0..data.int()? {
                if n % 4096 == 0 {
                    budget.check()?;
                }
                missing += u64::from(data.int()?);
            }
        }
        if let Some(index) = entry.class {
            report.classes[index].stats.total_branches += missing;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8]) -> Result<()> {
        let mut record = [Some(Unvisited {
            lines: 1,
            class: None,
        })];
        read(
            &mut Stream(bytes),
            &mut record,
            &mut Report::new(true),
            &Budget::seconds(1),
        )
    }

    #[test]
    fn limits_and_skips_extensions_by_their_declared_lengths() {
        let valid = [
            1, 0, 2, 7, 2, 0, 42, 42, 1, 9, 0, 0, 1, 1, 4, 255, 255, 255, 255, 31,
        ];
        parse(&valid).unwrap();
        for i in 1..valid.len() {
            assert!(
                parse(&valid[..i]).is_err(),
                "accepted truncated section at {i}"
            );
        }
        let mut invalid = valid;
        invalid[11] = 2;
        assert!(parse(&invalid).is_err());
        invalid = valid;
        invalid[9] = 8;
        assert!(parse(&invalid).is_err());
        assert!(parse(&[1, 0, 1, 1, 11, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 31]).is_err());
    }
}

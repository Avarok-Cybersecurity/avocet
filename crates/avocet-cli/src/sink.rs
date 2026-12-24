//! Where the encode loop's coded frames go, in decoding order: the stream, the
//! reconstruction dump (put back in output order), the per-type totals and the debug log.

use crate::plan::{CliPlan, LogLevel};
use crate::report::{self, RunTotals};
use crate::run::log;
use avocet::ext::NalType;
use avocet::{Data, Picture};
use std::io::Write;

/// Reconstructed frames that arrived before the frames shown ahead of them (B pictures),
/// held until those are written: the dump is in output order.
#[derive(Debug, Default)]
pub(crate) struct Reorder {
    next: i64,
    waiting: std::collections::BTreeMap<i64, Vec<u8>>,
}

/// A coded frame's bytes, and the profile line its SPS gives (when it has one).
pub(crate) struct Coded {
    pub bytes: Vec<u8>,
    pub profile: Option<String>,
}

impl Coded {
    pub fn of(data: &Data<'_>) -> Coded {
        let sps = (0..data.len())
            .map(|i| data.unit(i))
            .find(|u| u.nal_type() == NalType::Sps);
        Coded {
            bytes: data.entirety().to_vec(),
            profile: sps.and_then(|u| report::profile_text(u.as_ref())),
        }
    }
}

/// Where coded frames go: the stream, the reconstruction dump, the totals.
pub(crate) struct Sink<'a> {
    pub out: &'a mut dyn Write,
    pub dump: Option<&'a mut dyn Write>,
    pub reorder: Reorder,
    pub run: RunTotals,
}

impl Sink<'_> {
    /// Writes one coded frame (decoding order) and its reconstruction, logs it, counts it.
    pub fn emit(
        &mut self,
        plan: &CliPlan,
        err: &mut dyn Write,
        coded: &Coded,
        pic: &Picture,
        recon: Option<Vec<u8>>,
    ) -> Result<(), String> {
        if self.run.all.frames == 0
            && let Some(text) = &coded.profile
        {
            log(err, plan, LogLevel::Info, "avocet", text);
        }
        self.out
            .write_all(&coded.bytes)
            .map_err(|e| format!("could not write the output: {e}"))?;
        if let (Some(d), Some(r)) = (self.dump.as_deref_mut(), recon) {
            self.reorder.waiting.insert(pic.pts(), r);
            while let Some(r) = self.reorder.waiting.remove(&self.reorder.next) {
                d.write_all(&r)
                    .map_err(|e| format!("could not write the reconstruction: {e}"))?;
                self.reorder.next += 1;
            }
        }
        let (bytes, qp) = (coded.bytes.len() as u64, f64::from(pic.qp()));
        let (index, poc) = (self.run.all.frames, self.run.add(bytes, qp, pic));
        log(
            err,
            plan,
            LogLevel::Debug,
            "avocet",
            &report::debug_text(index, qp, poc, pic, bytes),
        );
        Ok(())
    }
}

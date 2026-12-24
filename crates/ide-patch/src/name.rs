//! Patch names. A local-time stamp plus the optional JIRA / remark / developer / version
//! fields; empty fields drop their `_` segment, as in the IntelliJ plugin.

use crate::PatchNameInput;

/// A local wall-clock time, fixed when the export starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    year: i16,
    month: i8,
    day: i8,
    hour: i8,
    minute: i8,
    second: i8,
    millis: i16,
}

impl Stamp {
    pub fn now() -> Self {
        Self::of(jiff::Zoned::now())
    }

    fn of(now: jiff::Zoned) -> Self {
        Self {
            year: now.year(),
            month: now.month(),
            day: now.day(),
            hour: now.hour(),
            minute: now.minute(),
            second: now.second(),
            millis: (now.subsec_nanosecond() / 1_000_000) as i16,
        }
    }

    #[cfg(test)]
    fn fixed() -> Self {
        Self { year: 2026, month: 12, day: 16, hour: 9, minute: 5, second: 7, millis: 42 }
    }

    /// `yyyyMMddHHmm` (FBIP names, source exports).
    pub fn compact_minutes(self) -> String {
        format!("{:04}{:02}{:02}{:02}{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }

    /// `yyyyMMddHHmmss`.
    pub fn compact(self) -> String {
        format!("{:04}{:02}{:02}{:02}{:02}{:02}", self.year, self.month, self.day, self.hour, self.minute, self.second)
    }

    /// `yyyyMMddHHmmssSSS` (iDOC names).
    pub fn compact_millis(self) -> String {
        format!("{}{:03}", self.compact(), self.millis)
    }

    /// `yyyy-MM-dd HH:mm:ss` (`packmetadata.xml`).
    pub fn readable(self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

fn push_segment(name: &mut String, value: &str) {
    if !value.is_empty() {
        name.push('_');
        name.push_str(value);
    }
}

/// `patch_fbip{version}_{17 digits}_{jira}_{remark}_{developer}`.
pub fn fbip(stamp: Stamp, input: &PatchNameInput) -> String {
    let mut name = String::from("patch_fbip");
    name.push_str(&input.version);
    name.push('_');
    name.push_str(&stamp.compact_millis());
    push_segment(&mut name, &input.jira);
    push_segment(&mut name, &input.remark);
    push_segment(&mut name, &input.developer);
    name
}

/// `YGD_{17 digits}_{jira}_{remark}_{developer}_{version}`.
pub fn idoc(stamp: Stamp, input: &PatchNameInput) -> String {
    let mut name = String::from("YGD_");
    name.push_str(&stamp.compact_millis());
    push_segment(&mut name, &input.jira);
    push_segment(&mut name, &input.remark);
    push_segment(&mut name, &input.developer);
    push_segment(&mut name, &input.version);
    name
}

/// `YGD_{17 digits}_前端补丁_{jira}_{remark}_{developer}_{version}`.
pub fn idoc_frontend_folder(stamp: Stamp, input: &PatchNameInput) -> String {
    let mut name = String::from("YGD_");
    name.push_str(&stamp.compact_millis());
    name.push_str("_前端补丁");
    push_segment(&mut name, &input.jira);
    push_segment(&mut name, &input.remark);
    push_segment(&mut name, &input.developer);
    push_segment(&mut name, &input.version);
    name
}

/// `source_export_{17 digits}`, the sources export's default zip name (to the millisecond,
/// so two exports within one minute never overwrite each other).
pub fn sources(stamp: Stamp) -> String {
    format!("source_export_{}", stamp.compact_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(version: &str, jira: &str, remark: &str, developer: &str) -> PatchNameInput {
        PatchNameInput {
            version: version.into(),
            jira: jira.into(),
            remark: remark.into(),
            developer: developer.into(),
        }
    }

    #[test]
    fn fbip_joins_the_version_without_a_separator() {
        let name = fbip(Stamp::fixed(), &input("82", "NC-1", "fix", "xjm"));
        assert_eq!(name, "patch_fbip82_20261216090507042_NC-1_fix_xjm");
        assert_eq!(fbip(Stamp::fixed(), &PatchNameInput::default()), "patch_fbip_20261216090507042");
    }

    #[test]
    fn idoc_has_millis_and_optional_segments() {
        assert_eq!(idoc(Stamp::fixed(), &input("8.3", "", "修复", "")), "YGD_20261216090507042_修复_8.3");
        assert_eq!(idoc(Stamp::fixed(), &PatchNameInput::default()), "YGD_20261216090507042");
    }

    #[test]
    fn frontend_folder_is_marked_and_sources_use_millis() {
        assert_eq!(
            idoc_frontend_folder(Stamp::fixed(), &input("", "", "", "xjm")),
            "YGD_20261216090507042_前端补丁_xjm"
        );
        assert_eq!(sources(Stamp::fixed()), "source_export_20261216090507042");
        assert_eq!(Stamp::fixed().readable(), "2026-12-16 09:05:07");
    }
}

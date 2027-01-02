//! Ordering describes tag syntax only. It cannot establish release availability.
use std::cmp::Ordering;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Dev(u32),
    Alpha(u32),
    Beta(u32),
    Rc(u32),
    Stable,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32, Stage);

impl Version {
    pub fn parse(id: &str) -> Option<Self> {
        fn number(s: &str) -> Option<u32> {
            s.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| s.parse().ok())?
        }
        let tag = id.strip_suffix("-mono").unwrap_or(id);
        let (base, suffix) = tag.split_once('-').unwrap_or((tag, "stable"));
        let mut parts = base.split('.');
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = number(parts.next().unwrap_or("0"))?;
        if parts.next().is_some() {
            return None;
        }
        let stage = if suffix == "stable" {
            Stage::Stable
        } else {
            let (name, n) = suffix.split_at(suffix.find(|c: char| c.is_ascii_digit())?);
            let n = number(n)?;
            match name {
                "dev" => Stage::Dev(n),
                "alpha" => Stage::Alpha(n),
                "beta" => Stage::Beta(n),
                "rc" => Stage::Rc(n),
                _ => return None,
            }
        };
        Some(Self(major, minor, patch, stage))
    }

    pub fn upgrade(self, next: Self) -> Option<Upgrade> {
        if next <= self || self.channel() != next.channel() {
            return None;
        }
        Some(if self.3 != Stage::Stable {
            Upgrade::Prerelease
        } else if self.0 != next.0 {
            Upgrade::Major
        } else if self.1 != next.1 {
            Upgrade::Minor
        } else {
            Upgrade::Patch
        })
    }

    pub fn series(self) -> (u32, u32) {
        (self.0, self.1)
    }
    pub fn channel(self) -> &'static str {
        match self.3 {
            Stage::Dev(_) => "DEV",
            Stage::Alpha(_) => "ALPHA",
            Stage::Beta(_) => "BETA",
            Stage::Rc(_) => "RC",
            Stage::Stable => "STABLE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Upgrade {
    Patch,
    Minor,
    Major,
    Prerelease,
}

// Reverse only the release order. Keep Standard first, and custom IDs last.
pub fn compare(a: &str, b: &str, descending: bool) -> Ordering {
    match (Version::parse(a), Version::parse(b)) {
        (Some(x), Some(y)) => {
            let order = if descending { y.cmp(&x) } else { x.cmp(&y) };
            order
                .then_with(|| a.ends_with("-mono").cmp(&b.ends_with("-mono")))
                .then_with(|| a.cmp(b))
        }
        (None, None) => a.cmp(b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
    }
}

#[test]
fn numeric_components_stages_and_ties() {
    for (a, b) in [("4.9", "4.10"), ("4.4.9", "4.4.10"), ("4.4", "4.4.1")] {
        assert!(compare(a, b, false).is_lt() && compare(a, b, true).is_gt());
    }
    let expected = [
        "4.4-dev3",
        "4.4-alpha1",
        "4.4-beta2",
        "4.4-beta10",
        "4.4-rc2",
        "4.4-rc10",
        "4.4-stable",
        "4.4.0-stable",
        "4.4-stable-mono",
        "4.4.0-stable-mono",
        "4.4.1-stable",
        "4.4.9-stable",
        "4.4.10-stable",
        "4.9-stable",
        "4.10-stable",
        "10.0-stable",
        "4.4-rc2-extra",
        "4.4-studio",
        "dev-stable",
        "nightly",
    ];
    let mut ids = expected;
    ids.reverse();
    ids.sort_by(|a, b| compare(a, b, false));
    assert_eq!(ids, expected);
    for id in &expected[16..] {
        assert!(Version::parse(id).is_none());
    }
}

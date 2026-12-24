//! Saved looks, and the rules that switch between them.

use serde::{Deserialize, Serialize};

use crate::effect::{Blend, Fx, Layer};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Top layer first.
    pub layers: Vec<Layer>,
}

impl Profile {
    /// The colors that stand for this profile in small swatches.
    pub fn tone(&self) -> Option<&Layer> {
        self.layers.iter().find(|l| l.stops.len() > 1).or(self.layers.first())
    }

    pub fn starters() -> Vec<Profile> {
        let l = |fx, colors: &[u32], speed, size, opacity, blend| Layer {
            speed, size, opacity, blend, ..Layer::new(fx, colors)
        };
        use Blend::*;
        let p = |id: &str, name: &str, layers| Profile { id: id.into(), name: name.into(), layers };
        vec![
            p("gold", "Gold hour", vec![
                l(Fx::Comet, &[0xFFF2D0, 0xFFB000], 45.0, 30.0, 80.0, Add),
                l(Fx::Wave, &[0xFFA200, 0xFF3D0A, 0x7A1CFF, 0xFF6A00], 24.0, 78.0, 100.0, Normal),
            ]),
            p("focus", "Deep focus", vec![
                l(Fx::Breathe, &[0xFF7A1E], 12.0, 50.0, 35.0, Normal),
                l(Fx::Fill, &[0xFFB870], 40.0, 50.0, 100.0, Normal),
            ]),
            p("race", "Race night", vec![
                l(Fx::Scanner, &[0xFFFFFF, 0xFF2A2A], 80.0, 40.0, 100.0, Add),
                l(Fx::Gradient, &[0xFF0A1E, 0xB00012, 0xFF5A00], 40.0, 50.0, 85.0, Normal),
            ]),
            p("storm", "Storm", vec![
                l(Fx::Lightning, &[0xFFFFFF, 0x9FD0FF], 60.0, 50.0, 100.0, Add),
                Layer { dir: 1, ..l(Fx::Rain, &[0xC8F3FF, 0x1467FF], 45.0, 50.0, 100.0, Normal) },
                l(Fx::Fill, &[0x0A2BB8], 40.0, 50.0, 55.0, Normal),
            ]),
            p("reef", "Reef", vec![l(Fx::Plasma, &[0x00E0B8, 0x0070FF, 0x5B2BFF, 0x00C2FF], 22.0, 70.0, 100.0, Normal)]),
        ]
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum When {
    /// Hours of the day. `to` at or before `from` runs past midnight. Day 0 is Monday, and a
    /// span belongs to the day it starts on.
    Time { from: u8, to: u8, days: [bool; 7] },
    /// While a program is running, by file name.
    App { exe: String },
    Idle { minutes: u32 },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub id: u64,
    pub on: bool,
    pub when: When,
    pub profile: String,
}

/// The facts rules are checked against.
#[derive(Clone, Debug, Default)]
pub struct Now {
    /// 0 is Monday.
    pub weekday: usize,
    pub hour: u8,
    pub idle_minutes: u32,
    /// Lower-case file names.
    pub apps: Vec<String>,
}

impl When {
    pub fn holds(&self, now: &Now) -> bool {
        match self {
            When::Time { from, to, days } => {
                let (today, before) = (days[now.weekday % 7], days[(now.weekday + 6) % 7]);
                if to > from {
                    today && (*from..*to).contains(&now.hour)
                } else {
                    (today && now.hour >= *from) || (before && now.hour < *to)
                }
            }
            When::App { exe } => !exe.is_empty() && now.apps.iter().any(|a| a.eq_ignore_ascii_case(exe)),
            When::Idle { minutes } => now.idle_minutes >= *minutes,
        }
    }
}

/// The first rule that applies. Order is priority.
pub fn winner<'a>(rules: &'a [Rule], now: &Now) -> Option<&'a Rule> {
    rules.iter().find(|r| r.on && r.when.holds(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(weekday: usize, hour: u8) -> Now {
        Now { weekday, hour, ..Now::default() }
    }

    #[test]
    fn night_rule_belongs_to_the_day_it_starts() {
        let mut days = [false; 7];
        days[4] = true; // Friday
        let w = When::Time { from: 22, to: 1, days };
        assert!(w.holds(&at(4, 22)));
        assert!(w.holds(&at(5, 0)), "Saturday 00:00 is still Friday night");
        assert!(!w.holds(&at(5, 1)));
        assert!(!w.holds(&at(4, 0)), "Friday 00:00 belongs to Thursday");
    }

    #[test]
    fn sunday_night_reaches_monday() {
        let mut days = [false; 7];
        days[6] = true;
        assert!(When::Time { from: 23, to: 2, days }.holds(&at(0, 1)));
    }

    #[test]
    fn first_matching_rule_wins() {
        let r = |id, on, when, p: &str| Rule { id, on, when, profile: p.into() };
        let rules = [
            r(1, false, When::Idle { minutes: 0 }, "off"),
            r(2, true, When::App { exe: "Game.exe".into() }, "race"),
            r(3, true, When::Time { from: 0, to: 0, days: [true; 7] }, "always"),
        ];
        let mut now = at(2, 12);
        assert_eq!(winner(&rules, &now).unwrap().id, 3);
        now.apps.push("game.exe".into());
        assert_eq!(winner(&rules, &now).unwrap().id, 2);
    }

    #[test]
    fn profiles_survive_a_file_round_trip() {
        let p = Profile::starters();
        let s = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Profile>>(&s).unwrap(), p);
    }
}

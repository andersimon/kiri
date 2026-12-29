//! The table: the seven tasks, the steps of each one, who does them and where each way of working stops.

use gpui_kit::SharedString;
use gpui_kit::assets::IconName;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

/// What is being made. These names are what gets saved, so they do not change when the visible ones do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    App,
    Code,
    Fix,
    Web,
    Graphics,
    Video,
    Research,
}

impl Task {
    pub const ALL: [Self; 7] =
        [Self::App, Self::Code, Self::Fix, Self::Web, Self::Graphics, Self::Video, Self::Research];

    /// What its texts are filed under in `locales/`.
    fn text_key(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Code => "code",
            Self::Fix => "fix",
            Self::Web => "web",
            Self::Graphics => "graphics",
            Self::Video => "video",
            Self::Research => "research",
        }
    }

    pub fn name(self) -> SharedString {
        t!(format!("flows.task.{}.name", self.text_key())).into_owned().into()
    }

    /// The line that sells it, under the name.
    pub fn tagline(self) -> SharedString {
        t!(format!("flows.task.{}.tagline", self.text_key())).into_owned().into()
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::App => IconName::AppWindow,
            Self::Code => IconName::CodeXml,
            Self::Fix => IconName::Wrench,
            Self::Web => IconName::Globe,
            Self::Graphics => IconName::Palette,
            Self::Video => IconName::Clapperboard,
            Self::Research => IconName::Telescope,
        }
    }

    pub fn steps(self) -> &'static [Step] {
        match self {
            Self::App => &APP,
            Self::Code => &CODE,
            Self::Fix => &FIX,
            Self::Web => &WEB,
            Self::Graphics => &GRAPHICS,
            Self::Video => &VIDEO,
            Self::Research => &RESEARCH,
        }
    }

    /// The numbers of the steps after which that way of working stops.
    pub fn stops(self, way: Way) -> impl Iterator<Item = usize> {
        self.steps().iter().enumerate().filter(move |(_, step)| step.stops(way)).map(|(n, _)| n)
    }
}

/// Who does a step: the head, which thinks and judges, or the hands, which write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    Head,
    Hands,
}

/// How far a step goes when it comes to stopping. Each level includes the ones before it: where it stops for someone who
/// leaves it all to the AI, it also stops for someone who wants only what matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Halt {
    /// Only with "Show me everything".
    Everything,
    /// Also with "Only what matters".
    KeyPoints,
    /// Always, also with "You do it".
    Always,
}

#[derive(Debug, PartialEq)]
pub struct Step {
    /// What it is saved by, and its texts are filed under: it does not change when the name does.
    pub key: &'static str,
    pub icon: IconName,
    pub maker: Maker,
    pub halt: Halt,
}

impl Step {
    /// Two words at most that say what happens, in the world of its task.
    pub fn name(&self) -> SharedString {
        t!(format!("flows.step.{}.name", self.key)).into_owned().into()
    }

    /// What happens in it, in one plain line.
    pub fn does(&self) -> SharedString {
        t!(format!("flows.step.{}.does", self.key)).into_owned().into()
    }

    pub fn stops(&self, way: Way) -> bool {
        match way {
            Way::Everything => true,
            Way::KeyPoints => self.halt >= Halt::KeyPoints,
            Way::YouDoIt => self.halt >= Halt::Always,
        }
    }
}

/// How the person wants to work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    Everything,
    #[default]
    KeyPoints,
    YouDoIt,
}

impl Way {
    pub const ALL: [Self; 3] = [Self::Everything, Self::KeyPoints, Self::YouDoIt];

    /// What its texts are filed under in `locales/`.
    fn text_key(self) -> &'static str {
        match self {
            Self::Everything => "everything",
            Self::KeyPoints => "key_points",
            Self::YouDoIt => "you_do_it",
        }
    }

    pub fn name(self) -> SharedString {
        t!(format!("flows.way.{}", self.text_key())).into_owned().into()
    }

    /// Where it stops, in the words of that task.
    pub fn checks(self, task: Task) -> SharedString {
        t!(format!("flows.checks.{}.{}", self.text_key(), task.text_key())).into_owned().into()
    }

    /// What is read under the question: what gets checked, and how many times it stops.
    pub fn summary(self, task: Task) -> String {
        let (what, times) = (self.checks(task), task.stops(self).count());
        match times {
            1 => t!("flows.summary_once", what = what).into_owned(),
            _ => t!("flows.summary_times", what = what, count = times).into_owned(),
        }
    }
}

const fn step(key: &'static str, icon: IconName, maker: Maker, halt: Halt) -> Step {
    Step { key, icon, maker, halt }
}

use Halt::{Always, Everything, KeyPoints};
use IconName::{
    AudioLines, AudioWaveform, Backpack, Binoculars, Briefcase, BookOpen, CarFront, CheckCheck, DraftingCompass,
    Dumbbell, Eye, FingerprintPattern, Flag, Footprints, Gavel, Gem, Glasses, Heart, HeartPulse, Images, LayoutGrid,
    Magnet, Megaphone, Mountain, Package, Pencil, Route, ScanEye, ScanFace, Scissors, ScrollText, Shirt,
    SlidersHorizontal, Snowflake, Sparkles, Stethoscope, Syringe, Thermometer, Volume2, Zap,
};
use Maker::{Hands, Head};

static APP: [Step; 6] = [
    step("app.aim", Sparkles, Head, Everything),
    step("app.plan", DraftingCompass, Head, Always),
    step("app.style", Eye, Head, KeyPoints),
    step("app.build", Dumbbell, Hands, Everything),
    step("app.break", Zap, Head, Everything),
    step("app.try", CarFront, Hands, Always),
];

static CODE: [Step; 6] = [
    step("code.scout", Binoculars, Head, Everything),
    step("code.route", Route, Head, Always),
    step("code.climb", Mountain, Hands, Everything),
    step("code.check", Backpack, Hands, Everything),
    step("code.review", ScanEye, Head, KeyPoints),
    step("code.summit", Flag, Head, Always),
];

static WEB: [Step; 6] = [
    step("web.aim", Megaphone, Head, Always),
    step("web.inspire", Gem, Head, Everything),
    step("web.style", Shirt, Head, KeyPoints),
    step("web.hook", Magnet, Hands, Everything),
    step("web.build", BookOpen, Hands, Everything),
    step("web.polish", ScanFace, Head, Always),
];

static GRAPHICS: [Step; 6] = [
    step("graphics.aim", AudioWaveform, Head, Always),
    step("graphics.inspire", Images, Head, Everything),
    step("graphics.sketch", Pencil, Hands, KeyPoints),
    step("graphics.polish", SlidersHorizontal, Hands, Everything),
    step("graphics.shrink", Glasses, Head, Everything),
    step("graphics.export", Package, Hands, Always),
];

static VIDEO: [Step; 7] = [
    step("video.aim", Heart, Head, Always),
    step("video.script", ScrollText, Head, Everything),
    step("video.storyboard", LayoutGrid, Head, KeyPoints),
    step("video.frames", Snowflake, Hands, Everything),
    step("video.sound", Volume2, Hands, Everything),
    step("video.edit", AudioLines, Hands, Everything),
    step("video.trim", Scissors, Head, Always),
];

static RESEARCH: [Step; 5] = [
    step("research.ask", Briefcase, Head, Always),
    step("research.hunt", Footprints, Hands, Everything),
    step("research.verify", FingerprintPattern, Hands, Everything),
    step("research.compare", CheckCheck, Head, KeyPoints),
    step("research.report", Gavel, Head, Always),
];

static FIX: [Step; 4] = [
    step("fix.catch", Thermometer, Hands, Everything),
    step("fix.trace", Stethoscope, Head, Always),
    step("fix.fix", Syringe, Hands, KeyPoints),
    step("fix.prove", HeartPulse, Head, Always),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::i18n::{DEFAULT, SPANISH};

    /// The text in that language, whatever the one in use is.
    fn said(key: &str, field: &str, locale: &str) -> String {
        t!(format!("flows.step.{key}.{field}"), locale = locale).into_owned()
    }

    #[test]
    fn every_task_has_steps_with_text_and_a_unique_key() {
        let mut keys = HashSet::new();
        for task in Task::ALL {
            assert!(!task.name().is_empty() && !task.tagline().is_empty());
            assert!(!task.steps().is_empty(), "{task:?}");
            for step in task.steps() {
                let (name, does) = (step.name(), step.does());
                // A missing text comes back as its key.
                assert!(!name.is_empty() && !does.is_empty() && !name.contains("flows.") && !does.contains("flows."), "{step:?}");
                assert!(keys.insert(step.key), "repeated: {}", step.key);
            }
        }
        assert_eq!(Task::ALL.map(|task| task.steps().len()), [6, 6, 4, 6, 6, 7, 5]);
    }

    #[test]
    fn names_are_lowercase_and_short_and_lines_are_short() {
        for step in Task::ALL.into_iter().flat_map(Task::steps) {
            for (locale, words) in [(DEFAULT, 2), (SPANISH, 3)] {
                let (name, does) = (said(step.key, "name", locale), said(step.key, "does", locale));
                assert!(name.chars().all(|c| c.is_lowercase() || c == ' '), "lowercase: {name}");
                assert!(name.split(' ').count() <= words, "{words} words at most: {name}");
                assert!(does.chars().count() <= 60, "too long: {does}");
            }
        }
    }

    #[test]
    fn no_step_name_repeats_in_any_workflow_in_either_language() {
        for locale in [DEFAULT, SPANISH] {
            let mut names = HashSet::new();
            for step in Task::ALL.into_iter().flat_map(Task::steps) {
                let name = said(step.key, "name", locale);
                assert!(names.insert(name.clone()), "repeated in {locale}: {name}");
            }
        }
    }

    #[test]
    fn no_icon_repeats_inside_a_workflow() {
        for task in Task::ALL {
            let icons: HashSet<String> = task.steps().iter().map(|step| format!("{:?}", step.icon)).collect();
            assert_eq!(icons.len(), task.steps().len(), "{task:?}");
        }
    }

    #[test]
    fn the_last_step_always_stops() {
        for task in Task::ALL {
            for way in Way::ALL {
                let last = task.steps().len() - 1;
                assert!(task.stops(way).any(|n| n == last), "{task:?} {way:?}");
            }
        }
    }

    #[test]
    fn each_way_stops_at_strictly_more_places_than_the_one_with_less_control() {
        for task in Task::ALL {
            let of = |way| task.stops(way).collect::<HashSet<_>>();
            let (all, key, few) = (of(Way::Everything), of(Way::KeyPoints), of(Way::YouDoIt));
            assert!(few.is_subset(&key) && few.len() < key.len(), "{task:?}");
            assert!(key.is_subset(&all) && key.len() < all.len(), "{task:?}");
            assert_eq!(key.len(), few.len() + 1, "{task:?}: one more place");
            assert_eq!(all.len(), task.steps().len());
        }
    }

    #[test]
    fn it_stops_where_the_table_says() {
        // By step number, counting from one: with "Only what matters" and with "You do it".
        let table: [(Task, &[usize], &[usize]); 7] = [
            (Task::App, &[2, 3, 6], &[2, 6]),
            (Task::Code, &[2, 5, 6], &[2, 6]),
            (Task::Fix, &[2, 3, 4], &[2, 4]),
            (Task::Web, &[1, 3, 6], &[1, 6]),
            (Task::Graphics, &[1, 3, 6], &[1, 6]),
            (Task::Video, &[1, 3, 7], &[1, 7]),
            (Task::Research, &[1, 4, 5], &[1, 5]),
        ];
        for (task, matters, you_do_it) in table {
            let numbers = |way| task.stops(way).map(|n| n + 1).collect::<Vec<_>>();
            assert_eq!(numbers(Way::KeyPoints), matters, "{task:?}");
            assert_eq!(numbers(Way::YouDoIt), you_do_it, "{task:?}");
        }
    }

    #[test]
    fn each_way_is_said_in_the_words_of_the_task() {
        assert_eq!(Way::Everything.summary(Task::Video), "You check every scene. It stops for you 7 times.");
        assert_eq!(Way::KeyPoints.summary(Task::Fix), "You check the cause, the fix and the proof. It stops for you 3 times.");
        assert_eq!(Way::YouDoIt.summary(Task::Web), "You check the idea and the finish. It stops for you 2 times.");
        assert_eq!(
            Way::YouDoIt.summary(Task::Research),
            "You check the question and the answer. It stops for you 2 times."
        );
        assert_eq!(Way::default(), Way::KeyPoints);
    }
}

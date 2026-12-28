//! The table: the six tasks, the steps of each one, who does them and where each way of working stops.

use gpui_kit::assets::IconName;
use serde::{Deserialize, Serialize};

/// What is being made. These names are what gets saved, so they do not change when the visible ones do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    App,
    Web,
    Graphics,
    Video,
    Research,
    Fix,
}

impl Task {
    pub const ALL: [Self; 6] = [Self::App, Self::Web, Self::Graphics, Self::Video, Self::Research, Self::Fix];

    pub fn name(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Web => "Website",
            Self::Graphics => "Graphics",
            Self::Video => "Video",
            Self::Research => "Research",
            Self::Fix => "Fix",
        }
    }

    /// The line that sells it, under the name.
    pub fn tagline(self) -> &'static str {
        match self {
            Self::App => "From idea to working app",
            Self::Web => "Pages people remember",
            Self::Graphics => "Logos, posters and posts",
            Self::Video => "Clips people finish",
            Self::Research => "Answers with proof",
            Self::Fix => "Bugs, gone for good",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::App => IconName::AppWindow,
            Self::Web => IconName::Globe,
            Self::Graphics => IconName::Palette,
            Self::Video => IconName::Clapperboard,
            Self::Research => IconName::Telescope,
            Self::Fix => IconName::Wrench,
        }
    }

    pub fn steps(self) -> &'static [Step] {
        match self {
            Self::App => &APP,
            Self::Web => &WEB,
            Self::Graphics => &GRAPHICS,
            Self::Video => &VIDEO,
            Self::Research => &RESEARCH,
            Self::Fix => &FIX,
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
    /// What it is saved by: it does not change when the name does.
    pub key: &'static str,
    /// One word that says what happens. It means the same in every task, and so it keeps its icon.
    pub name: &'static str,
    pub icon: IconName,
    /// What happens in it, in one plain line.
    pub does: &'static str,
    pub maker: Maker,
    pub halt: Halt,
}

impl Step {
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

    pub fn name(self) -> &'static str {
        match self {
            Self::Everything => "Show me everything",
            Self::KeyPoints => "Only what matters",
            Self::YouDoIt => "You do it",
        }
    }

    /// Where it stops, in the words of that task.
    pub fn checks(self, task: Task) -> &'static str {
        match (self, task) {
            (Self::Everything, Task::App | Task::Fix) => "every change",
            (Self::Everything, Task::Web) => "every section",
            (Self::Everything, Task::Graphics) => "every version",
            (Self::Everything, Task::Video) => "every scene",
            (Self::Everything, Task::Research) => "every source",
            (Self::KeyPoints, Task::App) => "the plan, the look and the finish",
            (Self::KeyPoints, Task::Web) => "the idea, the look and the finished page",
            (Self::KeyPoints, Task::Graphics) => "the idea, the sketch you pick and the files",
            (Self::KeyPoints, Task::Video) => "the idea, the storyboard and the final cut",
            (Self::KeyPoints, Task::Research) => "the question, the doubts and the answer",
            (Self::KeyPoints, Task::Fix) => "the cause, the fix and the proof",
            (Self::YouDoIt, Task::App) => "the plan and the finish",
            (Self::YouDoIt, Task::Web | Task::Graphics | Task::Video) => "the idea and the finish",
            (Self::YouDoIt, Task::Research) => "the question and the answer",
            (Self::YouDoIt, Task::Fix) => "the cause and the proof",
        }
    }

    /// What is read under the question: what gets checked, and how many times it stops.
    pub fn summary(self, task: Task) -> String {
        let times = task.stops(self).count();
        let times = if times == 1 { "once".to_string() } else { format!("{times} times") };
        format!("You check {}. It stops for you {times}.", self.checks(task))
    }
}

const fn step(
    key: &'static str,
    name: &'static str,
    icon: IconName,
    does: &'static str,
    maker: Maker,
    halt: Halt,
) -> Step {
    Step { key, name, icon, does, maker, halt }
}

use Halt::{Always, Everything, KeyPoints};
use IconName::{
    AudioLines, BadgeCheck, Bug, FileText, Film, Footprints, Hammer, Image, LayoutGrid, Lightbulb, Map,
    MessageCircleQuestionMark, Minimize2, MousePointerClick, Package, Pencil, Play, Scale, ScrollText, Scissors, Search,
    ShieldCheck, Sparkles, SwatchBook, Target, Zap,
};
use Maker::{Hands, Head};

static APP: [Step; 6] = [
    step("app.aim", "big idea", Target, "Who it's for, what it does, what to avoid", Head, Everything),
    step("app.plan", "game plan", Map, "Every screen, its words, and what gets built first", Head, Always),
    step("app.style", "three looks", SwatchBook, "Three versions of the main screen. You pick", Head, KeyPoints),
    step("app.build", "build it", Hammer, "One working piece at a time, empty screens included", Hands, Everything),
    step("app.break", "break it", Zap, "Wrong clicks, no data, errors: it tries them all", Head, Everything),
    step("app.try", "try it", Play, "You use it for real, it fixes what feels off", Hands, Always),
];

static WEB: [Step; 6] = [
    step("web.aim", "big idea", Target, "Who it's for, what it must do, what to avoid", Head, Always),
    step("web.inspire", "get inspired", Lightbulb, "Finds great pages and says why they work", Head, Everything),
    step("web.style", "three looks", SwatchBook, "Three real looks. You pick", Head, KeyPoints),
    step("web.hook", "the hook", MousePointerClick, "The first screen, where people stay or leave", Hands, Everything),
    step("web.build", "build it", Hammer, "The rest of the page, in that style", Hands, Everything),
    step("web.polish", "polish it", Sparkles, "On phone and computer, until nothing feels off", Head, Always),
];

static GRAPHICS: [Step; 6] = [
    step("graphics.aim", "big idea", Target, "What it says, who sees it, what to avoid", Head, Always),
    step("graphics.inspire", "get inspired", Lightbulb, "References, colors and type that fit you", Head, Everything),
    step("graphics.sketch", "three sketches", Pencil, "Three different ideas. You pick", Hands, KeyPoints),
    step("graphics.polish", "polish it", Sparkles, "Spacing, type and balance, one change at a time", Hands, Everything),
    step("graphics.shrink", "shrink test", Minimize2, "Does it still read at icon size?", Head, Everything),
    step("graphics.export", "export", Package, "Every file, ready to use", Hands, Always),
];

static VIDEO: [Step; 7] = [
    step("video.aim", "big idea", Target, "What people should feel, what to avoid", Head, Always),
    step("video.script", "script", ScrollText, "One sentence per scene", Head, Everything),
    step("video.storyboard", "storyboard", LayoutGrid, "Every scene sketched before you spend", Head, KeyPoints),
    step("video.frames", "still frames", Image, "One still per scene, before anything moves", Hands, Everything),
    step("video.sound", "add sound", AudioLines, "Music and voice set the pace", Hands, Everything),
    step("video.edit", "edit", Film, "Everything together, on the beat", Hands, Everything),
    step("video.trim", "final cut", Scissors, "Cuts every frame that drags", Head, Always),
];

static RESEARCH: [Step; 5] = [
    step("research.ask", "real question", MessageCircleQuestionMark, "What you really need to know", Head, Always),
    step("research.hunt", "go hunting", Search, "Searches wide, in many places", Hands, Everything),
    step("research.verify", "check sources", BadgeCheck, "Opens every link. No source, no claim", Hands, Everything),
    step("research.compare", "face off", Scale, "Where sources disagree, and why", Head, KeyPoints),
    step("research.report", "the verdict", FileText, "The answer, the proof and what's still unknown", Head, Always),
];

static FIX: [Step; 4] = [
    step("fix.catch", "catch it", Bug, "Makes the bug happen, with a failing test", Hands, Everything),
    step("fix.trace", "find why", Footprints, "Finds the cause, not the symptom", Head, Always),
    step("fix.fix", "fix it", IconName::Wrench, "Changes that and nothing else", Hands, KeyPoints),
    step("fix.prove", "prove it", ShieldCheck, "The test passes and nothing else broke", Head, Always),
];

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    #[test]
    fn every_task_has_steps_with_text_and_a_unique_key() {
        let mut keys = HashSet::new();
        for task in Task::ALL {
            assert!(!task.name().is_empty() && !task.tagline().is_empty());
            assert!(!task.steps().is_empty(), "{task:?}");
            for step in task.steps() {
                assert!(!step.name.is_empty() && !step.does.is_empty(), "{step:?}");
                assert!(keys.insert(step.key), "repeated: {}", step.key);
            }
        }
        assert_eq!(Task::ALL.map(|task| task.steps().len()), [6, 6, 6, 7, 5, 4]);
    }

    #[test]
    fn names_are_lowercase_with_two_words_at_most_and_lines_are_short() {
        for step in Task::ALL.into_iter().flat_map(Task::steps) {
            assert!(step.name.chars().all(|c| c.is_lowercase() || c == ' '), "lowercase: {}", step.name);
            assert!(step.name.split(' ').count() <= 2, "two words at most: {}", step.name);
            assert!(step.does.chars().count() <= 60, "too long: {}", step.does);
        }
    }

    #[test]
    fn a_repeated_name_keeps_its_icon() {
        let mut icons = HashMap::new();
        for step in Task::ALL.into_iter().flat_map(Task::steps) {
            assert_eq!(*icons.entry(step.name).or_insert(step.icon), step.icon, "{}", step.key);
        }
        // And two different words never share one.
        assert_eq!(icons.values().map(|icon| format!("{icon:?}")).collect::<HashSet<_>>().len(), icons.len());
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
        let table: [(Task, &[usize], &[usize]); 6] = [
            (Task::App, &[2, 3, 6], &[2, 6]),
            (Task::Web, &[1, 3, 6], &[1, 6]),
            (Task::Graphics, &[1, 3, 6], &[1, 6]),
            (Task::Video, &[1, 3, 7], &[1, 7]),
            (Task::Research, &[1, 4, 5], &[1, 5]),
            (Task::Fix, &[2, 3, 4], &[2, 4]),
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

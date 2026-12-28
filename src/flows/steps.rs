//! The table: the six tasks, the steps of each one, who does them and where each way of working stops.

use gpui_kit::assets::IconName;
use serde::{Deserialize, Serialize};

/// What is being made. These names are what gets saved, so they do not change when the visible ones do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    App,
    Web,
    Design,
    Video,
    Research,
    Fix,
}

impl Task {
    pub const ALL: [Self; 6] = [Self::App, Self::Web, Self::Design, Self::Video, Self::Research, Self::Fix];

    pub fn name(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Web => "Web",
            Self::Design => "Design",
            Self::Video => "Video",
            Self::Research => "Research",
            Self::Fix => "Fix",
        }
    }

    /// The line that sells it, under the name.
    pub fn tagline(self) -> &'static str {
        match self {
            Self::App => "From idea to something that works",
            Self::Web => "So it looks like no other",
            Self::Design => "Made to stick",
            Self::Video => "So they can't look away",
            Self::Research => "Answers you can check",
            Self::Fix => "Gone for good",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::App => IconName::AppWindow,
            Self::Web => IconName::Globe,
            Self::Design => IconName::Palette,
            Self::Video => IconName::Clapperboard,
            Self::Research => IconName::Telescope,
            Self::Fix => IconName::Wrench,
        }
    }

    pub fn steps(self) -> &'static [Step] {
        match self {
            Self::App => &APP,
            Self::Web => &WEB,
            Self::Design => &DESIGN,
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
    pub name: &'static str,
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
            (Self::Everything, Task::Design) => "every version",
            (Self::Everything, Task::Video) => "every scene",
            (Self::Everything, Task::Research) => "every source",
            (Self::KeyPoints, Task::App) => "the plan, each working piece and the finish",
            (Self::KeyPoints, Task::Web) => "the plan, the style and the finished page",
            (Self::KeyPoints, Task::Design) => "the plan, the idea you pick and the final files",
            (Self::KeyPoints, Task::Video) => "the plan, the storyboard and the final cut",
            (Self::KeyPoints, Task::Research) => "the question, the doubts and the conclusions",
            (Self::KeyPoints, Task::Fix) => "the cause, the fix and the proof",
            (Self::YouDoIt, Task::Research) => "the question and the conclusions",
            (Self::YouDoIt, Task::Fix) => "the cause and the proof",
            (Self::YouDoIt, _) => "the plan and the finish",
        }
    }

    /// What is read under the question: what gets checked, and how many times it stops.
    pub fn summary(self, task: Task) -> String {
        let times = task.stops(self).count();
        let times = if times == 1 { "once".to_string() } else { format!("{times} times") };
        format!("You check {}. It stops for you {times}.", self.checks(task))
    }
}

const fn step(key: &'static str, name: &'static str, does: &'static str, maker: Maker, halt: Halt) -> Step {
    Step { key, name, does, maker, halt }
}

use Halt::{Always, Everything, KeyPoints};
use Maker::{Hands, Head};

static APP: [Step; 5] = [
    step("app.ask", "Straight to the point", "Asks only what it needs to understand you", Head, Everything),
    step("app.plan", "The map", "The plan, in pieces you can see", Head, Always),
    step("app.build", "Hands on", "Builds one piece that already works", Hands, KeyPoints),
    step("app.test", "Shockproof", "Tests it and tries to break it", Hands, Everything),
    step("app.review", "Fresh eyes", "Reviewed by someone who didn't build it", Head, Always),
];

static WEB: [Step; 6] = [
    step("web.ask", "Straight to the point", "Asks who it's for, then shows you the plan", Head, Always),
    step("web.references", "A good eye", "Finds great pages and says why they work", Head, Everything),
    step("web.styles", "Three paths", "Three real styles, and you keep one", Head, KeyPoints),
    step("web.hero", "First impression", "The top of the page, where people decide", Hands, Everything),
    step("web.page", "The full page", "Everything else, in the same style", Hands, Everything),
    step("web.review", "Fresh eyes", "Checked on phone and desktop by someone who didn't build it", Head, Always),
];

static DESIGN: [Step; 7] = [
    step("design.ask", "Straight to the point", "Asks who you are, then shows you the plan", Head, Always),
    step("design.others", "The neighborhood", "Looks at what others do, so you stand out", Head, Everything),
    step("design.board", "The board", "Images, type and colors that fit you", Head, Everything),
    step("design.proposals", "Three bets", "Three different proposals, and you pick one", Hands, KeyPoints),
    step("design.refine", "Polish", "One change at a time, without losing what works", Hands, Everything),
    step("design.small", "The tiny test", "If it reads at icon size, it works", Head, Everything),
    step("design.files", "To go", "The files, ready to use", Hands, Always),
];

static VIDEO: [Step; 7] = [
    step("video.ask", "Straight to the point", "Asks what people should feel, then shows you the plan", Head, Always),
    step("video.script", "The story", "The script, one sentence per scene", Head, Everything),
    step("video.storyboard", "Comic strip", "Every scene sketched before you spend", Head, KeyPoints),
    step("video.stills", "Freeze frame", "One still per scene, before animating", Hands, Everything),
    step("video.sound", "Turn it up", "Music and voice set the rhythm", Hands, Everything),
    step("video.cut", "The cut", "Everything together, right on time", Hands, Everything),
    step("video.review", "Frame by frame", "Reviewed by someone who didn't edit it", Head, Always),
];

static RESEARCH: [Step; 5] = [
    step("research.question", "The right question", "Pins down what you need to know", Head, Always),
    step("research.search", "The hunt", "Searches in many places", Hands, Everything),
    step("research.sources", "To the source", "Opens every link; if it doesn't exist, it's out", Hands, Everything),
    step("research.compare", "Face-off", "Settles what doesn't add up", Head, KeyPoints),
    step("research.report", "Crystal clear", "The report, and what nobody knows yet", Head, Always),
];

static FIX: [Step; 4] = [
    step("fix.reproduce", "Catch it", "Makes the bug show itself, so it can't hide", Hands, Everything),
    step("fix.cause", "The root", "Finds the cause, not the symptom", Head, Always),
    step("fix.change", "The fix", "Changes that and nothing else", Hands, KeyPoints),
    step("fix.proof", "Never again", "A test that proves it", Head, Always),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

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
        assert_eq!(Task::ALL.map(|task| task.steps().len()), [5, 6, 7, 7, 5, 4]);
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
            (Task::App, &[2, 3, 5], &[2, 5]),
            (Task::Web, &[1, 3, 6], &[1, 6]),
            (Task::Design, &[1, 4, 7], &[1, 7]),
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
        assert_eq!(Way::YouDoIt.summary(Task::Web), "You check the plan and the finish. It stops for you 2 times.");
        assert_eq!(
            Way::YouDoIt.summary(Task::Research),
            "You check the question and the conclusions. It stops for you 2 times."
        );
        assert_eq!(Way::default(), Way::KeyPoints);
    }
}

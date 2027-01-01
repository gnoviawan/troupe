//! The jobs a person can hire for, each filled in.

use crate::crew_face::Face;

/// Hiring presets only describe work; the host still owns the hired member. Each job card
/// shows its own face, which picking the job gives the new teammate.
pub const JOBS: [(&str, Face, &str); 7] = [
    (
        "Writer",
        Face::new(1, 3, 0, 0, 4),
        "Write captions, product pages and the newsletter in our voice. Ask before publishing.",
    ),
    (
        "Scheduler",
        Face::new(4, 2, 1, 0, 2),
        "Help with bookings, reminders and the calendar. Ask before changing appointments.",
    ),
    (
        "Orders",
        Face::new(3, 1, 2, 0, 1),
        "Help with orders, stock and couriers. Ask before changing an order.",
    ),
    (
        "Website",
        Face::new(0, 0, 0, 1, 1),
        "Keep the shop site up to date. Ask before publishing changes.",
    ),
    (
        "Designer",
        Face::new(2, 6, 0, 0, 3),
        "Create promo images and menu boards. Ask before publishing.",
    ),
    (
        "Researcher",
        Face::new(5, 7, 1, 0, 5),
        "Research prices and suppliers. Cite sources and ask before taking action.",
    ),
    (
        "Custom",
        Face::new(0, 4, 3, 2, 0),
        "Describe what this teammate will do. Ask before taking external actions.",
    ),
];

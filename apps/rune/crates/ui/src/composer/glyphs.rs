//! Glyphs the generated catalog lacks, because it holds only what the React client exports.
//! Hugeicons stroke rounded at the app's 1.5 stroke, as the catalog is.

use rune::Icon;

/// Hugeicons Shield01: a mode that asks first.
pub static SHIELD: Icon = Icon {
    name: "Shield",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5"><path d="M18.7088 3.49534C16.8165 2.55382 14.5009 2 12 2C9.4991 2 7.1835 2.55382 5.29116 3.49534C4.36318 3.95706 3.89919 4.18792 3.4496 4.91378C3 5.63965 3 6.34248 3 7.74814V11.2371C3 16.9205 7.54236 20.0804 10.173 21.4338C10.9067 21.8113 11.2735 22 12 22C12.7265 22 13.0933 21.8113 13.8269 21.4338C16.4576 20.0804 21 16.9205 21 11.2371L21 7.74814C21 6.34249 21 5.63966 20.5504 4.91378C20.1008 4.18791 19.6368 3.95706 18.7088 3.49534Z" stroke-linecap="round" stroke-linejoin="round"></path></g>"##,
};

/// Hugeicons ShieldOff: a mode that skips every question.
pub static SHIELD_OFF: Icon = Icon {
    name: "ShieldOff",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5"><path d="M20.5455 14C20.8286 13.133 20.9922 12.1945 20.9922 11.1833V8.28029C20.9922 6.64029 20.9922 5.82028 20.5881 5.28529C20.184 4.75029 19.2703 4.49056 17.4429 3.9711C16.1944 3.6162 15.0938 3.18863 14.2145 2.79829C13.0156 2.2661 12.4161 2 11.9922 2C11.5682 2 10.9688 2.2661 9.7699 2.79829C9.52703 2.9061 9.26727 3.01676 8.99219 3.12793" stroke-linecap="round"></path><path d="M17.9922 18.1221C16.4419 19.7483 14.6235 20.8728 13.3982 21.5194C12.7911 21.8398 12.4876 22 11.9922 22C11.4968 22 11.1932 21.8398 10.5861 21.5194C8.05496 20.1836 2.99219 16.8085 2.99219 11.1834V8.28033C2.99219 6.64032 2.99219 5.82032 3.3963 5.28533C3.60583 5.00794 3.95235 4.80455 4.49219 4.60059" stroke-linecap="round"></path><path d="M1.99219 2L21.9922 22" stroke-linecap="round"></path></g>"##,
};

/// Hugeicons Slash: a slash command.
pub static SLASH: Icon = Icon {
    name: "Slash",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.99219 20L19.9922 4"/></g>"##,
};

/// Hugeicons Frame: the canvas and its layers.
pub static FRAME: Icon = Icon {
    name: "Frame",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2 6H22M2 18H22"/><path d="M6 22L6 2M18 22V2"/></g>"##,
};

/// Hugeicons FolderTree: the project's files.
pub static FOLDER_TREE: Icon = Icon {
    name: "FolderTree",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M12 7V5.33333C12 4.55608 12 4.16746 12.1405 3.86607C12.2896 3.54646 12.5465 3.28958 12.8661 3.14054C13.1675 3 13.5561 3 14.3333 3C14.7406 3 14.9443 3 15.1321 3.04949C15.3321 3.10217 15.519 3.19563 15.6811 3.324C15.8334 3.44459 15.9556 3.6075 16.2 3.93333L17 5H18.5C19.4346 5 19.9019 5 20.25 5.20096C20.478 5.33261 20.6674 5.52197 20.799 5.75C21 6.09808 21 6.56538 21 7.5C21 8.43462 21 8.90192 20.799 9.25C20.6674 9.47803 20.478 9.66739 20.25 9.79904C19.9019 10 19.4346 10 18.5 10H15C13.5858 10 12.8787 10 12.4393 9.56066C12 9.12132 12 8.41421 12 7Z"/><path d="M12 18V16.3333C12 15.5561 12 15.1675 12.1405 14.8661C12.2896 14.5465 12.5465 14.2896 12.8661 14.1405C13.1675 14 13.5561 14 14.3333 14C14.7406 14 14.9443 14 15.1321 14.0495C15.3321 14.1022 15.519 14.1956 15.6811 14.324C15.8334 14.4446 15.9556 14.6075 16.2 14.9333L17 16H18.5C19.4346 16 19.9019 16 20.25 16.201C20.478 16.3326 20.6674 16.522 20.799 16.75C21 17.0981 21 17.5654 21 18.5C21 19.4346 21 19.9019 20.799 20.25C20.6674 20.478 20.478 20.6674 20.25 20.799C19.9019 21 19.4346 21 18.5 21H15C13.5858 21 12.8787 21 12.4393 20.5607C12 20.1213 12 19.4142 12 18Z"/><path d="M8 7H7C6.07003 7 5.60504 7 5.22354 6.89778C4.18827 6.62038 3.37962 5.81173 3.10222 4.77646C3 4.39496 3 3.92997 3 3"/><path d="M3 3V13C3 14.8692 3 15.8038 3.40192 16.5C3.66523 16.9561 4.04394 17.3348 4.5 17.5981C5.19615 18 6.13077 18 8 18"/></g>"##,
};

/// Lucide Gauge: a usage limit.
pub static GAUGE: Icon = Icon {
    name: "Gauge",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="m12 14 4-4"></path><path d="M3.34 19a10 10 0 1 1 17.32 0"></path></g>"##,
};

/// Hugeicons PauseCircle: a stopped chat.
pub static CIRCLE_PAUSE: Icon = Icon {
    name: "CirclePause",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"></circle><path d="M9.5 9L9.5 15M14.5 9V15"></path></g>"##,
};

/// Hugeicons CornerDownRight: a queued prompt that joins the running turn.
pub static CORNER_DOWN_RIGHT: Icon = Icon {
    name: "CornerDownRight",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M19 15H12C8.22876 15 6.34315 15 5.17157 13.8284C4 12.6569 4 10.7712 4 7V4"></path><path d="M15 20C15 20 20 16.3176 20 15C20 13.6824 15 10 15 10"></path></g>"##,
};

/// A filled square: stops the running turn.
pub static STOP: Icon = Icon {
    name: "Stop",
    view: 24.0,
    body: r##"<rect x="3" y="3" width="18" height="18" rx="2" fill="currentColor"></rect>"##,
};

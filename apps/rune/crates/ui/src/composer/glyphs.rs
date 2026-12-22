//! Mode glyphs the generated catalog lacks, because it holds only what the React client exports.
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

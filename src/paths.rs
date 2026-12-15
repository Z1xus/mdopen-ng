use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

const PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'%')
    .add(b'?')
    .add(b'#')
    .add(b'"')
    .add(b'<')
    .add(b'>')
    .add(b'`')
    .add(b'{')
    .add(b'}');
pub const LIMIT: u64 = 32 * 1024 * 1024;

pub fn encode(path: &str) -> String {
    utf8_percent_encode(path, PATH).to_string()
}

pub fn valid(path: &str) -> bool {
    !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|segment| {
            segment != ".."
                && !segment.eq_ignore_ascii_case(".git")
                && !segment.eq_ignore_ascii_case(".env")
        })
}

pub fn repository(name: &str) -> bool {
    let component = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    name.split_once('/')
        .is_some_and(|(owner, repo)| component(owner) && component(repo))
}

use forge_core::{Trigger, WorkflowDocument};

/// A workflow without a push trigger is not implicitly run on every push.
pub fn matches_push(document: &WorkflowDocument, branch: &str) -> bool {
    document.triggers.iter().any(|trigger| match trigger {
        Trigger::GitPush { branches } => {
            branches.is_empty() || branches.iter().any(|pattern| glob_matches(pattern, branch))
        }
        _ => false,
    })
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let (mut p, mut v, mut star, mut retry) = (0, 0, None, 0);
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();
    while v < value.len() {
        if p < pattern.len() && (pattern[p] == value[v] || pattern[p] == b'?') {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            retry = v;
        } else if let Some(star_at) = star {
            retry += 1;
            v = retry;
            p = star_at + 1;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

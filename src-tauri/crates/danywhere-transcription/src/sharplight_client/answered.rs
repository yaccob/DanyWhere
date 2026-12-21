/// Who answered a request to a Sharplight server or to its sign-in, as far
/// as its status and its kind tell: the one rule the model list, a piece,
/// the sign-in's exchange and its renewal read alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    /// Something in between, in the server's place ([`in_between`]),
    /// whatever its status says: the server isn't reached.
    InBetween,
    /// The server, which is busy (429 or 503) and asks to come back later.
    Busy,
    /// The server, with any other answer.
    Server,
}

/// [`Answered`] for `status`, where `in_between` says whether the answer
/// is a page of something in between.
pub fn answered_as(status: u16, in_between: bool) -> Answered {
    if in_between || status == 511 {
        Answered::InBetween
    } else if matches!(status, 429 | 503) {
        Answered::Busy
    } else {
        Answered::Server
    }
}

/// [`Answered`] for `response`.
pub fn answered_by(response: &reqwest::Response) -> Answered {
    answered_as(response.status().as_u16(), in_between(response))
}

/// Whether `response` comes from something in between the app and the
/// server rather than from the server: a page in HTML (a hotel's or a
/// company's sign-in page, a proxy's block page, also after a redirect),
/// or `511 Network Authentication Required`. A Sharplight server answers
/// its API in JSON, its refusals too.
pub fn in_between(response: &reqwest::Response) -> bool {
    in_between_by(
        response.status().as_u16(),
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// [`in_between`] by an answer's status and its `Content-Type`, for a
/// client other than reqwest (the live words' WebSocket handshake).
pub(crate) fn in_between_by(status: u16, content_type: Option<&str>) -> bool {
    status == 511
        || content_type.is_some_and(|kind| {
            kind.trim_start()
                .get(..9)
                .is_some_and(|start| start.eq_ignore_ascii_case("text/html"))
        })
}

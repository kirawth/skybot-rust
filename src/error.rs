//! Errors, and what users get to see of them.

use std::borrow::Cow;

use kido::client::ErrorContext;
use kido::http::HttpError;

use crate::app::App;
use crate::ui;

/// An expected failure, such as a missing setting. The user sees the text as it is.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct UserError(Cow<'static, str>);

/// Ends a handler with a text for the user.
pub fn refuse<T>(text: impl Into<Cow<'static, str>>) -> kido::Result<T> {
    Err(UserError(text.into()).into())
}

/// Discord's error codes that the bot tells apart.
pub mod code {
    pub const UNKNOWN_CHANNEL: u32 = 10003;
    pub const UNKNOWN_GUILD: u32 = 10004;
    pub const UNKNOWN_MEMBER: u32 = 10007;
    pub const UNKNOWN_USER: u32 = 10013;
    pub const UNKNOWN_BAN: u32 = 10026;
    pub const MISSING_ACCESS: u32 = 50001;
    pub const CANNOT_MESSAGE_USER: u32 = 50007;
    pub const MISSING_PERMISSIONS: u32 = 50013;
    pub const INVALID_FORM_BODY: u32 = 50035;
}

pub fn has_code(error: &HttpError, codes: &[u32]) -> bool {
    error.discord().is_some_and(|error| codes.contains(&error.code))
}

/// Answers the user when a handler failed. What they cannot do anything about goes to the log instead.
pub async fn report(failed: ErrorContext<App>, error: kido::Error) {
    let text = if let Some(UserError(text)) = error.downcast_ref() {
        text.as_ref()
    } else if error
        .downcast_ref::<HttpError>()
        .is_some_and(|error| has_code(error, &[code::MISSING_PERMISSIONS, code::MISSING_ACCESS]))
    {
        tracing::warn!(handler = failed.name, %error, "Discord refused a request");
        "Discord refused that. Check my permissions, my role's position and the channel's settings."
    } else {
        tracing::error!(handler = failed.name, %error, "a handler failed");
        "Something went wrong. Try again in a moment."
    };
    if let Some(ctx) = failed.context
        && let Err(error) = ctx.reply(ui::failure(text)).await
    {
        tracing::warn!(handler = failed.name, %error, "could not tell the user about an error");
    }
}

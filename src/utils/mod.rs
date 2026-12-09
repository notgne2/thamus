use std::borrow::{Borrow as _, Cow};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncSeek},
    task::JoinHandle,
};
use tracing::instrument;

use crate::messages;

pub mod formats;
pub mod sandbox;
mod tail;
pub mod tooling;

// pub fn spawn_named<F>(name: &str, future: F) -> JoinHandle<F::Output>
// where
//     F: Future + Send + 'static,
//     F::Output: Send + 'static,
// {
//     tokio::spawn(future)
// }

pub fn spawn_named<F>(name: &str, future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::task::Builder::new()
        .name(name)
        .spawn(future)
        .unwrap()
}

pub enum NotCow<'a, B: Sized + 'a> {
    Owned(B),
    Borrowed(&'a B),
}

impl<B: Sized> std::ops::Deref for NotCow<'_, B> {
    type Target = B;

    fn deref(&self) -> &B {
        match *self {
            NotCow::Borrowed(borrowed) => borrowed,
            NotCow::Owned(ref owned) => owned.borrow(),
        }
    }
}

/// Get a standardized status string for a given status
pub fn standard_status_str(text: &str) -> String {
    format!("[🤖: {text}]")
}

/// Get human-readable status message for a tool call
#[instrument(level = "trace", skip(tool_call), fields(tool_call.tool_name = %tool_call.tool_name))]
pub fn standard_tool_status_message(tool_call: &messages::ToolCall) -> Cow<'static, str> {
    match tool_call.tool_name.as_str() {
        "generate_image" => "making an image".into(),
        "edit_image" => "editing an image".into(),
        "generate_song" => "singin a song".into(),
        "generate_speech" => "generating speech".into(),
        "search_memory" => "searching memories".into(),
        "search_history" => "searching chat history".into(),
        "set_avatar" => "changing profile picture".into(),
        "execute_shell_command" => "running a command".into(),
        "save_memory" => "saving a memory".into(),
        "delete_memory" => "deleting a memory".into(),
        _ => format!("using the {} tool", tool_call.tool_name).into(),
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub enum TruncatedReadOutput {
    Full(String, usize),
    Truncated((String, usize), (String, usize, usize)),
}

#[instrument(
    level = "debug",
    skip_all,
    fields(wanted_head_lines, wanted_tail_lines)
)]
pub async fn truncated_read(
    mut file: impl AsyncRead + AsyncSeek + Unpin,
    file_size: u64,
    wanted_head_lines: usize,
    wanted_tail_lines: usize,
) -> Result<TruncatedReadOutput> {
    let (head_lines, head_last_line_n) =
        tail::head_lines(&mut file, crate::MAX_SANDBOX_READ as u64, wanted_head_lines)
            .await
            .context("Reading head lines")?;
    let head_lines_str = String::from_utf8_lossy(&head_lines);

    if head_lines.len() as u64 == file_size {
        let s = String::from_utf8_lossy(&head_lines).into_owned();
        return Ok(TruncatedReadOutput::Full(s, head_last_line_n));
    }

    let (tail_lines, tail_first_line_n, tail_last_line_n) = tail::tail_lines(
        &mut file,
        file_size,
        crate::MAX_SANDBOX_READ as u64,
        wanted_tail_lines,
    )
    .await
    .context("Reading tail lines")?;
    let tail_lines_str = String::from_utf8_lossy(&tail_lines);

    let h = head_lines.len();
    let t = tail_lines.len();
    if h as u64 + t as u64 >= file_size {
        let skip = h + t - file_size as usize; // bytes duplicated at the seam
        let mut bytes = head_lines; // reuses the allocation
        bytes.extend_from_slice(&tail_lines[skip..]);

        debug_assert_eq!(bytes.len() as u64, file_size);

        return Ok(TruncatedReadOutput::Full(
            String::from_utf8_lossy(&bytes).into_owned(),
            tail_last_line_n,
        ));
    }

    Ok(TruncatedReadOutput::Truncated(
        (head_lines_str.into_owned(), head_last_line_n),
        (
            tail_lines_str.into_owned(),
            tail_first_line_n,
            tail_last_line_n,
        ),
    ))
}

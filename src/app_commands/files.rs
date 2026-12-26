//! Files going out with a command or a form.
use serde_json::{Value, json};

/// A file for an ATTACHMENT option, already uploaded (`Client::stage_files`). The option's value is
/// the file's index in the list given to `attach_files`, as a number.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandAttachment {
    pub filename: String,
    pub uploaded_filename: String,
    pub spoiler: bool,
}

/// Fills a type-2 or type-5 body's `data.attachments` as Discord's client does: `id` is the index as a
/// string. Not verified: that a modal's uploads (`O.OW`) take the same shape as a command's.
pub fn attach_files(body: &mut Value, files: &[CommandAttachment]) {
    let files: Vec<Value> = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut a = json!({ "id": i.to_string(), "filename": f.filename, "uploaded_filename": f.uploaded_filename });
            if f.spoiler {
                a["is_spoiler"] = json!(true);
            }
            a
        })
        .collect();
    body["data"]["attachments"] = json!(files);
}

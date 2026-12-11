//! The images of the open conversation that the image viewer steps through
//! and shows along its film strip.
//!
//! Only messages already loaded count: the strip never pages in older
//! history, which needs a refresh the person asked for.

use super::{Account, App, Image, Overlay, Preview};
use crate::html::{Block, RichText};
use crate::model::Message;

/// Inline images of `messages` by source URL, oldest first, each once.
/// A channel post's replies follow the post, and a forwarded message's
/// images follow the forward's own.
pub fn images_of(messages: &[Message]) -> Vec<String> {
    let mut album = Vec::new();
    for message in messages {
        collect(message, &mut album);
    }
    album
}

fn collect(message: &Message, album: &mut Vec<String>) {
    if !message.deleted {
        push_images(&message.body, album);
        if let Some(forwarded) = &message.forwarded {
            push_images(&forwarded.body, album);
        }
    }
    for reply in &message.replies {
        collect(reply, album);
    }
}

fn push_images(body: &RichText, album: &mut Vec<String>) {
    for block in &body.blocks {
        if let Block::Image { src, .. } = block
            && !album.contains(src)
        {
            album.push(src.clone());
        }
    }
}

impl Account {
    /// The open conversation's album (see [`images_of`]).
    pub fn album(&self) -> Vec<String> {
        self.open
            .as_ref()
            .and_then(|open| self.conversation(open))
            .map(|conversation| images_of(&conversation.messages))
            .unwrap_or_default()
    }
}

impl App {
    /// Shows a message image, by source URL, in the viewer, asking for its
    /// bytes when the cache does not hold them.
    pub(in crate::app) fn apply_view_image(&mut self, src: String, ctx: &egui::Context) {
        let missing = match self.media.get(&src).cloned() {
            Some(Image::Ready(uri)) => {
                !crate::images::contains(ctx, &uri) && !self.restore_local_image(&uri, ctx)
            }
            Some(Image::Loading | Image::Missing) => false,
            None => true,
        };
        if missing {
            self.apply(crate::model::Action::LoadMedia(src.clone()), ctx);
        }
        self.overlay = Some(Overlay::ImagePreview(Preview::Message(src)));
    }

    /// Moves the viewer `step` images along the album; it stops at either end.
    pub(in crate::app) fn apply_step_image(&mut self, step: i8, ctx: &egui::Context) {
        let Some(Overlay::ImagePreview(Preview::Message(src))) = &self.overlay else {
            return;
        };
        let album = self.album();
        let Some(index) = album.iter().position(|item| item == src) else {
            return;
        };
        let Some(next) = index
            .checked_add_signed(isize::from(step))
            .and_then(|next| album.get(next))
        else {
            return;
        };
        let next = next.clone();
        self.apply_view_image(next, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, html: &str) -> Message {
        Message {
            id: id.into(),
            body: crate::html::parse(html),
            ..Message::default()
        }
    }

    fn img(src: &str) -> String {
        format!("<p>look</p><img src=\"{src}\">")
    }

    #[test]
    fn the_album_lists_images_oldest_first_once_each() {
        let messages = vec![
            message("1", &img("a")),
            message("2", "<p>no picture</p>"),
            message("3", &format!("{}{}", img("b"), img("c"))),
            message("4", &img("a")),
        ];
        assert_eq!(images_of(&messages), ["a", "b", "c"]);
    }

    #[test]
    fn replies_and_forwards_follow_their_message_and_deleted_ones_are_left_out() {
        let mut root = message("1", &img("root"));
        root.replies = vec![message("2", &img("reply")), {
            let mut gone = message("3", &img("gone"));
            gone.deleted = true;
            gone
        }];
        let mut forward = message("4", &img("own"));
        forward.forwarded = Some(Box::new(crate::model::Forwarded {
            body: crate::html::parse(&img("forwarded")),
            ..Default::default()
        }));
        assert_eq!(
            images_of(&[root, forward]),
            ["root", "reply", "own", "forwarded"]
        );
    }
}

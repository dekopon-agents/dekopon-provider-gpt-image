//! Pure image command grammar. Piped text is represented only by a marker until invocation.
use clap::{Args, Parser, Subcommand};
use dekopon_provider_sdk::provider::{Proposal, Usage};

use crate::{Edit, Generate, GptImage, input};

/// Ends `image generate --help`: how one call becomes a GIF.
const GENERATE_GIF: &str = r#"To make a GIF, draw all its frames in one call, so that the subject and the place stay the same. Put your own subject and movement in place of the penguin's, and say what moves and how far, or most of the picture stands still:
  image generate --prompt "A 3x3 sprite sheet, nine equal square frames without borders, of a penguin in a yellow scarf doing a happy dance on ice. Same camera, same size and same background in every frame, a small step of the movement in each, and the last frame leads back into the first, a smooth loop."

Then cut that picture, chat-asset:N, into the GIF, where you have `raster`:
  raster gif chat-asset:N --grid 3x3 --delay 120"#;

/// Ends `image edit --help`: what an edit can disturb, and how one becomes a GIF.
const EDIT_GIF: &str = r#"An edit redraws the whole picture, so small things elsewhere in it can change.

To make one thing in a photo blink or change, edit it once, then join the photo and the edit, where you have `raster`. Here the photo is chat-asset:1 and the edit chat-asset:2; --resize takes the `size` in the edit's result, so that both frames fit:
  image edit --image chat-asset:1 --prompt "The same photo with the cat's eyes closed. Everything else stays exactly as it is."
  raster gif chat-asset:1 chat-asset:2 --delay 700 --resize 1254x1254

To make the whole picture move, ask one edit for all the frames: use the prompt and the `raster` line that `image generate --help` ends with, and say the sheet is "of the attached picture, redrawn exactly as it is", then what moves."#;

#[derive(Parser)]
#[command(
    name = "image",
    version,
    about = "Generate and edit images with GPT Image",
    // The long page has a byte limit, so only the short one lists the options. The template
    // applies to both pages and clap's own list can't be hidden from one, hence `after_help`.
    help_template = "{about-with-newline}\n{usage-heading} {usage}\n\nCommands:\n{subcommands}{after-help}",
    after_help = "Options:\n  -h, --help     Print help (see more with '--help')\n  -V, --version  Print version",
    after_long_help = "",
    long_about = "Generate and edit images with GPT Image. Each call redraws the picture: 20-40 s, small quota. Result without a file? It was made and counted, not attached. Scenes and characters work well. Text, numbers and positions are approximate. For motion, draw all frames in one call: `image generate --help`. For exact charts, shapes or smooth paths, use code in a VM via `ssh` if available. A `refused` result means the safety system blocked the request; that decision is final, so do not retry it or rephrase the prompt and try again.\nEach later step resends opened PNGs (often 2-5 MB, about a second).\nFor a preview, where available: `raster convert chat-asset:N --resize 1024x1024 --format jpeg`."
)]
pub struct Image {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Generate one new image from a prompt
    #[command(after_long_help = GENERATE_GIF)]
    Generate(GenerateArgs),
    /// Remix one to five images with a prompt
    #[command(after_long_help = EDIT_GIF)]
    Edit(EditArgs),
}

#[derive(Args)]
struct GenerateArgs {
    /// What to draw; the service picks quality, size, and format. `-` reads the piped value
    #[arg(long, value_name = "TEXT", required = true)]
    prompt: String,
}

#[derive(Args)]
struct EditArgs {
    /// A reference image: chat-asset:<N>. Repeatable, up to 5; PNG, JPEG or WebP
    #[arg(long = "image", value_name = "REF", required = true)]
    images: Vec<String>,
    /// How to change the images; the service picks quality, size, and format. `-` reads the piped value
    #[arg(long, value_name = "TEXT", required = true)]
    prompt: String,
}

pub(crate) fn propose(args: Image, stdin_piped: bool) -> Result<Proposal<GptImage>, Usage> {
    match args.action {
        Action::Generate(args) => {
            let piped_prompt = args.prompt == "-";
            if piped_prompt && !stdin_piped {
                return Err(Usage::new(
                    "image generate --prompt -: nothing was piped in",
                ));
            }
            if !piped_prompt {
                input::validate_prompt(&args.prompt).map_err(|e| Usage::new(e.to_string()))?;
            }
            Ok(Proposal::to::<Generate>(input::GenerateInput {
                prompt: args.prompt,
                piped_prompt,
            }))
        }
        Action::Edit(args) => {
            input::validate_images(&args.images).map_err(|e| Usage::new(e.to_string()))?;
            let piped_prompt = args.prompt == "-";
            if piped_prompt && !stdin_piped {
                return Err(Usage::new("image edit --prompt -: nothing was piped in"));
            }
            if !piped_prompt {
                input::validate_prompt(&args.prompt).map_err(|e| Usage::new(e.to_string()))?;
            }
            Ok(Proposal::to::<Edit>(input::EditInput {
                prompt: args.prompt,
                images: args.images,
                piped_prompt,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dekopon_provider_sdk::{CommandRunOutcome, provider};
    fn words(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| (*s).into()).collect()
    }
    fn rendered(args: &[&str]) -> (String, String, u8) {
        match provider::command::<GptImage>(&words(args), false) {
            CommandRunOutcome::Rendered {
                stdout,
                stderr,
                status,
            } => (stdout, stderr, status),
            _ => panic!("expected rendered result for {args:?}"),
        }
    }

    #[test]
    fn help_and_version_render_on_stdout_at_zero() {
        for args in [&["--help"][..], &["-h"][..]] {
            let (stdout, stderr, status) = rendered(args);
            assert_eq!(status, 0, "{args:?}");
            assert!(stdout.starts_with("Generate and edit images with GPT Image"));
            assert!(stdout.contains("Usage: image <COMMAND>"));
            assert!(stdout.contains("generate") && stdout.contains("edit"));
            assert!(stderr.is_empty());
        }
        let (stdout, stderr, status) = rendered(&["generate", "--help"]);
        assert_eq!(status, 0);
        assert!(stdout.contains("Usage: image generate --prompt <TEXT>"));
        assert!(stdout.contains("the service picks quality, size, and format"));
        assert!(stderr.is_empty());
        let (stdout, stderr, status) = rendered(&["edit", "--help"]);
        assert_eq!(status, 0);
        assert!(stdout.contains("--image <REF>") && stdout.contains("chat-asset:<N>"));
        assert!(stderr.is_empty());
        let (stdout, stderr, status) = rendered(&["--version"]);
        assert_eq!(status, 0);
        assert_eq!(stdout, format!("image {}\n", env!("CARGO_PKG_VERSION")));
        assert!(stderr.is_empty());
    }

    fn assert_holds(page: &str, facts: &[&str]) {
        for fact in facts {
            assert!(page.contains(fact), "{fact:?} is not in:\n{page}");
        }
    }

    #[test]
    fn first_page_says_when_to_draw_and_stays_short() {
        let (page, _, status) = rendered(&["--help"]);
        assert_eq!(status, 0);
        assert!(page.len() <= 900, "{} bytes:\n{page}", page.len());
        assert_holds(
            &page,
            &[
                "Each call redraws the picture: 20-40 s, small quota.",
                "Result without a file? It was made and counted, not attached.",
                "Scenes and characters work well. Text, numbers and positions are approximate.",
                "For motion, draw all frames in one call: `image generate --help`.",
                "For exact charts, shapes or smooth paths, use code in a VM via `ssh` if available.",
                "A `refused` result means the safety system blocked the request; that decision is final, so do not retry it or rephrase the prompt and try again.",
                "\nEach later step resends opened PNGs (often 2-5 MB, about a second).\n",
                "\nFor a preview, where available: `raster convert chat-asset:N --resize 1024x1024 --format jpeg`.\n",
            ],
        );
    }

    #[test]
    fn generate_help_ends_with_a_sheet_of_nine_frames_and_its_cut() {
        let (page, _, status) = rendered(&["generate", "--help"]);
        assert_eq!(status, 0);
        assert_holds(
            &page,
            &[
                "draw all its frames in one call",
                "say what moves and how far",
                "image generate --prompt \"A 3x3 sprite sheet, nine equal square frames without borders, of ",
                "Same camera, same size and same background in every frame",
                "a small step of the movement in each",
                "the last frame leads back into the first, a smooth loop.",
                "where you have `raster`",
            ],
        );
        assert!(
            page.trim_end()
                .ends_with("\n  raster gif chat-asset:N --grid 3x3 --delay 120"),
            "{page}"
        );
    }

    #[test]
    fn edit_help_says_what_can_change_and_how_to_make_a_photo_move() {
        let (page, _, status) = rendered(&["edit", "--help"]);
        assert_eq!(status, 0);
        assert_holds(
            &page,
            &[
                "An edit redraws the whole picture, so small things elsewhere in it can change.",
                "To make one thing in a photo blink or change, edit it once, then join the photo and the edit, where you have `raster`.",
                "\n  image edit --image chat-asset:1 --prompt \"",
                "\n  raster gif chat-asset:1 chat-asset:2 --delay 700 --resize ",
                "ask one edit for all the frames",
                "`image generate --help` ends with",
                "of the attached picture, redrawn exactly as it is",
            ],
        );
    }

    #[test]
    fn help_examples_run_as_printed() {
        for (verb, capability) in [
            ("generate", "gpt-image.generate"),
            ("edit", "gpt-image.edit"),
        ] {
            let (page, _, _) = rendered(&[verb, "--help"]);
            let line = page
                .lines()
                .find_map(|line| line.strip_prefix("  image "))
                .expect("an example");
            let (flags, prompt) = line.split_once(" \"").expect("a quoted prompt");
            let prompt = prompt.strip_suffix('"').expect("a closing quote");
            assert!(!prompt.contains(['"', '$', '`', '\\']), "{prompt}");
            let mut args: Vec<&str> = flags.split(' ').collect();
            args.push(prompt);
            let CommandRunOutcome::Proposed {
                capability: proposed,
                input,
                ..
            } = provider::command::<GptImage>(&words(&args), false)
            else {
                panic!("{line}")
            };
            assert_eq!(proposed.as_str(), capability);
            assert_eq!(input["prompt"], prompt);
        }
    }

    #[test]
    fn short_help_leaves_the_guidance_to_long_help() {
        let options = "\n\nOptions:\n  -h, --help     Print help (see more with '--help')\n  -V, --version  Print version\n";
        let (page, _, _) = rendered(&["-h"]);
        assert!(page.ends_with(options), "{page}");
        let (_, bare, _) = rendered(&[]);
        assert!(bare.ends_with(options), "{bare}");
        for args in [&["-h"][..], &["generate", "-h"][..], &["edit", "-h"][..]] {
            let (page, _, status) = rendered(args);
            assert_eq!(status, 0, "{args:?}");
            assert!(page.len() <= 500, "{args:?}: {} bytes", page.len());
            for word in ["quota", "raster", "ssh", "sheet", "refused"] {
                assert!(!page.contains(word), "{args:?} says {word}:\n{page}");
            }
        }
    }

    #[test]
    fn usage_renders_on_stderr_with_exit_two() {
        for args in [
            &[][..],
            &["bogus"][..],
            &["generate"][..],
            &["generate", "--prompt"][..],
            &["generate", "a tangerine"][..],
            &["edit", "--prompt", "remix"][..],
            &["edit", "--image", "chat-asset:1"][..],
        ] {
            let (stdout, stderr, status) = rendered(args);
            assert_eq!(status, 2, "{args:?}");
            assert!(stdout.is_empty(), "{args:?}: {stdout}");
            assert!(!stderr.is_empty(), "{args:?}");
        }
        for args in [
            &["bogus"][..],
            &["generate"][..],
            &["generate", "--prompt"][..],
        ] {
            assert!(rendered(args).1.starts_with("error: "), "{args:?}");
        }
        for (args, expected) in [
            (&[][..], "Usage: image <COMMAND>"),
            (&["bogus"][..], "Usage: image <COMMAND>"),
            (&["generate"][..], "Usage: image generate --prompt <TEXT>"),
            (
                &["edit", "--prompt", "remix"][..],
                "Usage: image edit --image <REF>",
            ),
        ] {
            assert!(rendered(args).1.contains(expected), "{args:?}");
        }
    }
    #[test]
    fn proposal_keeps_pipe_marker_not_contents() {
        let argv = words(&["generate", "--prompt", "-"]);
        let CommandRunOutcome::Proposed {
            capability, input, ..
        } = provider::command::<GptImage>(&argv, true)
        else {
            panic!("proposal")
        };
        assert_eq!(capability.as_str(), "gpt-image.generate");
        assert_eq!(input, serde_json::json!({"prompt":"-", "pipedPrompt":true}));
        assert!(matches!(
            provider::command::<GptImage>(&argv, false),
            CommandRunOutcome::Failed { .. }
        ));
        let CommandRunOutcome::Proposed {
            capability, input, ..
        } = provider::command::<GptImage>(
            &words(&["edit", "--image", "chat-asset:2", "--prompt", "-"]),
            true,
        )
        else {
            panic!("edit")
        };
        assert_eq!(capability.as_str(), "gpt-image.edit");
        assert_eq!(input["images"], serde_json::json!(["chat-asset:2"]));
    }
    #[test]
    fn invalid_references_never_enter_proposals() {
        let args = words(&[
            "edit",
            "--image",
            "data:image/png;base64,AA",
            "--prompt",
            "x",
        ]);
        assert!(matches!(
            provider::command::<GptImage>(&args, false),
            CommandRunOutcome::Failed { .. }
        ));
    }

    #[test]
    fn every_ignored_flag_is_refused_by_name() {
        for flag in [
            "--quality",
            "--size",
            "--background",
            "--model",
            "--output-format",
        ] {
            let (stdout, stderr, status) = rendered(&["generate", "--prompt", "x", flag, "high"]);
            assert_eq!(status, 2, "{flag}");
            assert!(stdout.is_empty());
            assert!(
                stderr.contains(flag) && stderr.contains("unexpected argument"),
                "{flag}: {stderr}"
            );
        }
    }

    #[test]
    fn rendered_text_has_no_escape_bytes() {
        for args in [
            &["--help"][..],
            &["-h"][..],
            &["--version"][..],
            &["generate", "--help"][..],
            &["edit", "--help"][..],
            &["bogus"][..],
            &["generate"][..],
        ] {
            let (stdout, stderr, _) = rendered(args);
            assert!(
                !stdout.contains('\u{1b}') && !stderr.contains('\u{1b}'),
                "{args:?}"
            );
        }
    }
}

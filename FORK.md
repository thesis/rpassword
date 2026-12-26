# Fork divergence from upstream

This is a first-party fork of `rpassword`, for `kin`. Keep the diff small
and track upstream.

## What changed

* **The password is typed into locked memory.** `src/locked.rs` holds it
  in a `shrouded` buffer (mlock, guard pages, zeroize-on-drop) of 1,024
  bytes, in place of a heap `String` that can reach swap. A longer
  password is an error.
* **Every read returns a `ShroudedString`**, where upstream returns a
  `String`.
* **On Unix, input left unread when a prompt ends is discarded.** After a
  paste of several lines, upstream leaves the rest for the shell to run.
* **Echo is off before the prompt shows.** Upstream shows the prompt
  first, so what is typed in between appears on the screen.
* **Ctrl-D ends the prompt's line**, as Enter and Ctrl-C do.

The character being decoded still passes through ordinary memory, one at
a time.

## New dependency

* **`shrouded`** (crates.io).

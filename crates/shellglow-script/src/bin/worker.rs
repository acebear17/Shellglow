// SPDX-License-Identifier: GPL-3.0-only
//! The worker process: runs one script handed to it over standard input, then ends.

fn main() {
    shellglow_script::worker::serve()
}

# GUC Station

A native Windows app for students of the German University in Cairo, written in Rust with
[Iced](https://iced.rs). One sign-in covers the student portal, the CMS and university mail.

It's unofficial: not made or endorsed by the GUC.

- **Home:** today's classes, your next exam, portal notifications and your latest mail
- **Courses:** grades, attendance with warning levels, CMS announcements and files (previous semesters' too) with a built-in PDF viewer, evaluations
- **Semester:** class schedule, exam seats, transcript and payments
- **Mail:** read, search, reply, and send with attachments
- **Calculators:** your GPA, and what you still need in a course
- Windows notifications for new mail, grades and portal notifications, while it waits by the clock

## Download

Get the newest zip from [Releases](https://github.com/WISPOFLIFE/guc-station/releases), extract it and open
`GUC Station.exe`. There's nothing to install. It needs Windows 10 or 11 (64-bit).

The app starts with Windows unless you turn that off in Settings. To remove it, turn off "Start with
Windows" and sign out in Settings, quit it from its icon by the clock, then delete its folder and
`%LOCALAPPDATA%\GUC Station`.

## Privacy

The app talks only to `*.guc.edu.eg`, plus GitHub to look for updates, and collects nothing.
See the [privacy policy](PRIVACY.md).

## Code signing policy

Releases aren't signed yet, so Windows may warn you the first time you open one. Once the project is accepted
by [SignPath Foundation](https://signpath.org), this will apply: free code signing provided by
[SignPath.io](https://signpath.io), certificate by SignPath Foundation.

- Committers and reviewers: [WISPOFLIFE](https://github.com/WISPOFLIFE)
- Approvers: [WISPOFLIFE](https://github.com/WISPOFLIFE)
- [Privacy policy](PRIVACY.md)

Only zips built by [GitHub Actions](.github/workflows/build.yml) from this repository will be signed, and each
one needs an approver's OK.

## Build and run

```bash
cargo run
```

Needs the Rust toolchain and the Visual Studio C++ build tools. `cargo run --release` builds the small,
fast exe, but its last step takes a few minutes because the whole program is optimised at once.

## How it talks to GUC

- `apps.guc.edu.eg` and `cms.guc.edu.eg` are IIS sites that only accept NTLM. `src/ntlm.rs` implements
  NTLMv2 and `src/client.rs` keeps each host on one keep-alive connection, because NTLM authenticates
  the connection rather than the request.
- The servers only offer TLS 1.2 CBC ciphers, which rustls refuses, so reqwest uses the OS TLS stack.
- Mail goes through Exchange Web Services (`/EWS/Exchange.asmx`), which takes the same NTLM sign-in.
  OWA itself uses a forms login. Sending saves a draft, adds any attachments, then sends it, because
  EWS only adds attachments to a saved item.
- Portal pages are ASP.NET WebForms. `src/page.rs` pulls out tables, links, dropdowns and form
  state, and replays postbacks (`__VIEWSTATE`, `__EVENTTARGET`) when you pick an option.
- Section URLs come from links on the portal home page, with fallbacks in `src/portal.rs`.

## Writing parsers against real pages

Page layouts are only guessed until someone looks at real markup. To save every section's raw HTML to
`fixtures/` (git-ignored, because it holds personal data):

```powershell
$env:GUC_USER = "firstname.lastname"; $env:GUC_PASS = "..."; cargo run --bin probe
```

Without those variables, the probe uses the sign-in the app saved with "Keep me signed in".
`cargo run --bin probe -- drafts` checks mail sending by building drafts addressed to yourself and
deleting them again; it never sends. In the app, Settings → Troubleshooting saves the pages too.

## Layout

| Path | What |
|------|------|
| `src/ntlm.rs`, `src/client.rs` | NTLM, cookies, redirects |
| `src/page.rs` | WebForms page parsing and postbacks |
| `src/portal.rs` | Section discovery, GPA and letter grades |
| `src/academic.rs` | Schedule, exams, grades, attendance, transcript and CMS parsers |
| `src/announcement.rs` | Reads the rich text announcement on a CMS course page; `src/notice.rs` draws it |
| `src/mail.rs` | EWS reading, searching, attachments and sending |
| `src/creds.rs` | Saved sign-in in Windows Credential Manager |
| `src/main.rs`, `src/views.rs`, `src/screens.rs` | App state and screens |
| `src/motion.rs`, `src/skeleton.rs`, `src/toast.rs` | Animations, loading placeholders, and the messages at the bottom right |
| `src/theme.rs`, `src/icons.rs`, `src/settings.rs`, `src/tools.rs`, `src/equal_row.rs` | Themes, icons, preferences, downloads, calculators, layout |
| `src/pdf.rs` | In-app PDF viewing with Windows' built-in PDF engine |
| `src/update.rs` | Checking GitHub releases and updating in place |
| `src/bin/probe.rs` | Saves real pages for writing parsers |
| `assets/` | IBM Plex Sans (with its licence) and the app's icons and pixel art |
| `packaging/windows/` | The read-me that goes in the download zip, and the script that makes the zip |
| `.github/workflows/build.yml` | Tests every push and builds the zip |

## Releasing

1. Set the new version in `Cargo.toml` and the first line of `packaging/windows/README.txt`, build once so
   `Cargo.lock` follows, then commit and push.
2. Push a tag with the same number, e.g. `git tag 0.5.2` and `git push origin 0.5.2`. GitHub Actions tests it,
   builds the zip and puts it on a draft release.
3. Try the zip, write the notes, and publish the draft. The app finds updates from published releases.

## License

[MIT](LICENSE). The IBM Plex Sans font is under the
[SIL Open Font License](assets/fonts/LICENSE-IBM-Plex.txt).

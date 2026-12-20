# Security Policy

Ashcord injects code into the Discord client, so I take security seriously.
Thank you for helping keep its users safe.

## Supported versions

Only the **latest release** gets security fixes. If you're on an older
version, update first and check whether the problem is still there.

| Version        | Supported |
|----------------|-----------|
| Latest release | Yes       |
| Anything older | No        |

## Reporting a vulnerability

**Please do not open a public issue for security problems.**

Report it privately through GitHub instead:

1. Go to the repository's **Security** tab.
2. Click **Report a vulnerability**.
3. Describe the problem, how to reproduce it, and what an attacker could do
   with it.

This uses GitHub's private vulnerability reporting. Only I can see your
report, and I can work on a fix and an advisory together with you before
anything is made public.

I aim to acknowledge reports within a few days. Ashcord is a spare-time
project, so a fix may take longer, but I will keep you posted and credit you
in the advisory unless you'd rather stay anonymous.

## What's in scope

- **The launcher** (`ashcord.exe`): how it finds, starts and injects into
  Discord.
- **The loader** (`ashcord_loader.dll`) and everything it runs inside the
  client, including the mods.
- **The installer** (`scripts/install.ps1`) and the files and shortcut it
  creates.
- **Hijacking the injection**: anything that would let another program or user
  get its own code loaded into Discord through Ashcord, such as DLL search
  order problems, writable install paths, or tricking the launcher into
  starting the wrong executable.
- Settings or theme files that could make Ashcord do more than intended
  (for example, code execution through a crafted `settings.toml`).

## Out of scope

- Problems in Discord itself. Report those to Discord.
- The fact that Discord can tell a client is modded. Ashcord doesn't hide, by
  design.
- Attacks that already need full control of your Windows account. At that
  point an attacker doesn't need Ashcord.

## Keep secrets out of reports

Never post your Discord token, cookies, passwords or unredacted logs in public
issues, pull requests or discussions. Ashcord's logs aren't meant to contain
secrets, but check before you share. If a log or crash dump might contain
sensitive data, only attach it to a private vulnerability report.

If you think you've leaked your token, change your Discord password right
away. That resets the token.

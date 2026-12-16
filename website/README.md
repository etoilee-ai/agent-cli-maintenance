# Agent Doctor

The static Astro homepage links to the two CLI checkers, the PATH simulator and a developer page with TypeScript, Rust and Swift quick starts. The browser reads pasted reports locally. No backend, analytics or model API is required. The **More tools** link jumps to cards for Catch (conversation search), OpenHoot (offline dictation and voice tasks on macOS 15+), and HeyDeer (pull request review). All logos and illustrations are served locally.

English uses the original URLs. Simplified Chinese is available under `/zh-cn/` relative to the site base. The header switches languages on the same page. Keep both strings in each `t(english, chinese)` call up to date. Only translate interface text. Commands, protocol fields and pasted values must stay unchanged.

Open either checker with `?demo=1` to preview a built-in example without running a command. The demo link keeps the language and checker but never contains report data. Use **Check my setup** to leave the demo. Each language has four 1200 × 630 social preview images in `public/` or `public/zh-cn/`.

Both checkers suggest `doctor <provider> --probe` by default. This runs available launchers to read their versions. Uncheck **Check versions** before copying to inspect files only. For npm versions after 0.6.5, the command adds `--interactive` for optional clipboard transfer. The checker reads the clipboard only on **Paste & analyze**. Use **Paste manually** if clipboard access is unavailable.

The result card highlights the next action. Use **View full report** for all launchers and guidance. Analysis is offline. For a measured stable npm installation, clicking **Check for updates** requests the official package’s latest version from registry.npmjs.org without sending the report, installed version or paths. Other installation methods use their original installer. The page never changes a local installation.

If you paste a terminal summary, use the suggested JSON command to retry. With multiple measured copies on PATH, keep the one your terminal already uses or review the other directory. Test a trusted change before saving it. The checker keeps the original goal and latest report in memory until you finish, clear or leave the page. Only fixed directory templates can produce a copyable PATH test. Custom paths get manual guidance. The optional npm target comes from the validated registry response. Choose **I updated · Verify version** after updating in the terminal. A PATH recheck alone keeps the update available.

## Local preview on macOS

Use Node.js 24. From the repository root, build the local binary first so that the checker can show a runnable command before npm publication.

```sh
cargo build --locked --bin agent-cli-maintenance
export LOCAL_DOCTOR="$PWD/target/debug/agent-cli-maintenance"
cd website
npm ci --ignore-scripts
npm run check
npm run build
DOCTOR_TEST_BINARY="$LOCAL_DOCTOR" npm test
npm run preview
```

Open http://127.0.0.1:4873/agent-cli-maintenance/ . Set DOCTOR_CHROME to the absolute path of a Chromium executable to run the offline browser tests against a production build. The integration test uses local fixtures and overrides both providers. Use `npm run dev` for live updates. The optional LOCAL_DOCTOR override embeds a local shell path in the generated HTML. Never deploy that output.

To exercise the interactive flow with an unpublished local npm build, set LOCAL_DOCTOR to the absolute path of its executable `npm/cli.mjs` with bundled binaries and set LOCAL_FIX=1. Native binaries use the default plan-only preview. Production uses the version pinned above and enables the interactive wrapper for 0.6.1 or newer. The 0.6.0 checker offers a read-only plan. Recheck keeps just the previous report in this tab for comparison, and clearing or leaving the page discards it.

## GitHub Pages

The production build runs in a clean checkout without LOCAL_DOCTOR. Production commands pin the CLI version from the root package.json. Deployment checks that this version exists on npm. After registry verification for a new version, select **GitHub Actions** as the Pages source, set the repository Actions variable `AGENT_DOCTOR_PAGES=true` and run **Agent Doctor website** on main. Subsequent website changes on main deploy automatically when the pinned version is available. For a version bump, rerun the website workflow on main after publishing the CLI. Pull requests only build and test.

The default canonical home is https://etoilee-ai.github.io/agent-cli-maintenance/ . The sitemap lives at `/agent-cli-maintenance/sitemap.xml`. A project site does not own the host-level robots.txt. To move the site, set SITE_ORIGIN to the new origin and SITE_BASE to the path with leading and trailing slashes. Rebuild, check the sitemap, update incoming links and redirect old URLs.

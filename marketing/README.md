# Holtty's website

The page at [holtty.davydautech.org](https://holtty.davydautech.org): what Holtty is, a demo you can click, and a
download for each system, with the visitor's own system first. Built with Astro as a static site (every page is
built once and served as files), styled with Tailwind and shadcn/ui, and hosted on Vercel.

```bash
npm ci
npm run dev       # http://localhost:4321
npm run build     # type-check, then build into dist/
npm run og        # redraw public/og.png, the link preview image (needs ImageMagick)
npm run wasm      # rebuild the demo's core, src/lib/demo/holtty_web.wasm (needs Rust and wasm32-unknown-unknown)
```

## How it fits together

- `src/pages/index.astro` is the page. The demo (`src/components/Demo.tsx`) is the only React that runs in the
  browser, and only once it scrolls into view.
- `src/lib/demo/` is the demo itself: a copy of the app in plain DOM and canvas. Its readings come from
  `holtty_web.wasm`, Holtty's own core built for WebAssembly from `crates/holtty-web`: a simulator plays the
  scenario picked above the window (a build, a game, a leak…) on the machine in `data.ts`, and holtty-core keeps
  the history, words the overview's cards and lays out their dots, as in the app. The `.wasm` is committed, so
  Vercel needs no Rust: after changing `crates/holtty-core` or `crates/holtty-web`, run `npm run wasm` and commit
  it. When the app changes what a page shows, change `src/lib/demo/data.ts` too.
- The window's own buttons work: maximize is full screen, minimize sends it to the app's icon, and close shows
  the desktop behind it (`src/lib/demo/desk.ts`), where "Become the leak" starts a snake game on the dot grid.
- `src/layouts/Layout.astro` names the visitor's system on `<html data-os>` before the first paint, and CSS shows
  the matching download button. Phones get every system.
- `src/lib/release.ts` reads the latest release from GitHub at build time for the version and the download
  links. Set `GITHUB_TOKEN` in the build's environment to stay clear of GitHub's rate limit for anonymous calls.

## Deploying

On Vercel, the project's Root Directory is `marketing`; everything else is in `vercel.json`. Pushes to `main`
deploy it. The Release workflow also calls the deploy hook in the `VERCEL_DEPLOY_HOOK` secret after publishing,
so the version and links update with each release.

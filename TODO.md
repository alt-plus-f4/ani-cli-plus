# TODO

## A custom UI instead of Raycast
- [ ] Build our own app as the main interface, so it is not tied to Raycast (which is macOS only). It should run on
      macOS, Linux and Windows and use the `ani` binary's JSON commands (`--search-json`, `--history-json`,
      `--episodes-json`, `--cine-json`, `--letterboxd-json`, `--mark`, …) and `ani --id … ` for playback, the same
      way the Raycast extension does today.
      Covers: one search with the anime / movies / series filter, continue watching, the episode grid (filler,
      watched, up next), details with posters and ratings (AniList, MAL, IMDb, Letterboxd), your MAL list and
      Letterboxd, tracker actions, and the playback progress toasts (`ANI_CLI_STATUS_FILE`).
      Not started: keep the Raycast extension working until the app can replace it.

## Later
- [ ] A real Windows run (playback, the watcher, notifications, Task Scheduler) on a Windows machine.
- [ ] Optional interactive pickers in the terminal again (the shell version had fzf with posters and an episode grid).

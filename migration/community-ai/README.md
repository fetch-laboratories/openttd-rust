# Community scripts and add-ons

`packages.json` pins what the [worlds](../../tools/simulation/worlds.py) and `newgrf-profile` play with from OpenTTD's online content service: AIs, game scripts, their libraries and NewGRFs, by version, content MD5 and archive SHA-256. Nothing of them is committed or uploaded ([ADR 0015](../../docs/adr/0015-third-party-test-content.md)).

```sh
python3 -m tools.simulation.community_ai fetch   # download, check and unpack into .local/community-ai
```

- An archive is fetched from `https://bananas-cdn.openttd.org/<kind>/<uid>/<md5>/<file>`, checked against its SHA-256 on every use and linked, as the `.tar` the game reads, into each run. A missing or damaged one fails the scenario.
- **Add a package** with a row whose `license` and `md5` come from its entry in the [content metadata](https://github.com/OpenTTD/BaNaNaS) and from the game's own console (`content update`, then `content state <name>`, which prints the full MD5).
- **Licences.** An add-on set must have a licence compatible with GPLv2 (the approved plan of #1624). A script may have any licence that lets anyone run it, such as GPLv3 or CC-BY-SA: nothing of it is changed, linked or passed on.
- **Choose a script** that is maintained, runs on 15.3 without an error, and still acts after a save is loaded. Play it with `python3 -m tools.simulation.worlds audition` first: a script that needs a library its author did not declare dies in its first tick, and the game goes on without it.
- **Not usable** is a script that the original does not repeat: `audition` and `grow` play the original twice and refuse it.
  - One that reads the clock (`GetSystemTime`): Renewed Village Growth waits for a random time.
  - One with whole objects as table keys, which the script engine files by address: AAAHogEx played the same for its first years, then two runs of one game parted (#1624).
  - One that prints or branches on the game's build number, which differs between the two builds: Trans AI. Only the comparison with the port shows this kind.
- **Not usable in a grown world:** LuDiAI AfterFix, which the game ends when it is saved soon after it was loaded.
- Every script library in the file is installed for every world; the scripts import them by version.

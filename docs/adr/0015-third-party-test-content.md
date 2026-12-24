---
status: accepted
may change: user
---
# Other people's test content is not committed or uploaded

The fork tests the game with content written by other people: AIs from OpenTTD's online content service and sets of NewGRF mods (add-on vehicles, buildings and graphics). Much of it is licensed under the GPL, which requires anyone who redistributes it to offer the matching source. The repo is public, so committing or uploading that content would make the fork a redistributor.

Test inputs made by other people, such as AIs and NewGRF mod sets, are not committed to the repo or uploaded from CI. They are downloaded by pinned version and checksum into an ignored folder.

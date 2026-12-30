Generated firmware staging area.

For unreleased versions, build all four boards in a clean checkout and run
python3 pc/scripts/stage-release-firmware.py --local-build-dir firmware/.pio/build
from the repository root. See pc/README.md for the list of build targets.

For matching releases, run python3 pc/scripts/stage-release-firmware.py.
The script checks the four WiFi6 and Pico images against latest-release.json.
Use --assets-dir with local release archives to work offline.
Do not commit generated binaries or mix board models or chip revisions.

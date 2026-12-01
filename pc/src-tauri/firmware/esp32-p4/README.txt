Generated firmware staging area.

Run the workspace build entry: ./build test-package --prune-intermediate.
It builds Pico/WiFi6 v1/v3, verifies one clean source commit, board/revision,
image hashes, wireless capabilities and size budgets, then stages these files.
Do not commit generated binaries or reuse an older image for a new package.
The original versioned binaries remain available in Git history.

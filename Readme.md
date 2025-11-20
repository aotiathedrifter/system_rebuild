# System Failure (2025 Rebuild)

by Aotia Dusk

![Screenshot 1](assets/screenshots/Screenshot1.png)

This project is a rebuild of an old school/personal project I made years ago, but rewritten in Rust, and using only assets I have permission to distribute as I wish. I've tried to match the visuals and gameplay as closely as I can, though I had to replace the sound effects and "game over" text. I've also ended up fixing a few bugs, given the nature of recoding the project from scratch after over 8 years of experience.

There's still more I want to do with the project, but the first goal I wanted to reach was something I've wanted basically since I finished the old version of the project. As it was a project build up from other school projects while learning game engine development (and software development in general), the structure was both rushed and poorly built. The old version was basically as complex as it could be without being a pain to expand. So I've wanted to remake the project in something that's easier to work with than my old game engine project. (I'm still proud of what I built, all things considered, but it's not a codebase I want to keep working in.)

## Notes
* I don't currently have an options menu (or any menu, for that matter), but there's some settings available in `assets/config.yaml`. You'll need to restart the game for them to take effect.
* There's no save/load feature yet, but it's also a small enough game that you shouldn't need one, yet. It was balanced with a student project showcase in mind, and should be completable in ~5 minutes. (If the trees show up in the starting room, you win. Congrats!)
* It's technically possible to get an impossible generation if you're particularly unlucky. If all the paths dead-end and you can't complete the game, restart the program and try again. (Something to fix in the future, but not an immediate priority.)

## Setup
### Prebuilt
I'll be adding prebuilt binaries, but building from source should be relatively straightforward.

### Windows
I haven't tested Windows yet with the current version of the project, but it may be as simple as running `cargo run` in the project root folder (assuming you have [Rust](https://rust-lang.org/) installed).

### Linux
This version currently uses GLFW. This part seemed to work fine on Windows with just `cargo run`, but on Ubuntu needed a manual build. The following _may_ be enough (assuming you have CMake, maybe pkg-config, and I'm not sure what else installed):

```
git clone https://github.com/glfw/glfw.git
cd glfw
cmake -S . -B build
cd build
make
sudo make install
```

## Controls
The controls are mostly configurable, but by default:
* Click to focus the window and lock the cursor (not configurable)
* Left Alt to release the cursor
* Escape to quit
* WASD to move
* Left Shift to sprint
* R to restart on death
* F for debug modes

## Features
* Portal rendering (None of the rooms are actually next to each other. They're all connected via portals.)
* Randomized map layout (Rooms are pulled randomly, and are generated with randomized chances for pickups and enemies, and randomized light colors)
* (Technically) moddable. Models can be specified by the config, and rooms are defined in plaintext .yaml files. (Also, you're looking at the source code.) I plan to add better tools for this eventually.
* Rain and bloom shaders! (They're not all that fancy, and the bloom could be more efficient, but I like them.)

## Credits
* Font: "Pixel Bitmap Fonts" by frostyfreeze at [frostyfreeze.itch.io](https://frostyfreeze.itch.io/pixel-bitmap-fonts-png-xml) (Modified by me to add box drawing characters, and align the remaining characters to ASCII)
* Everything else: Me (Aotia Dusk)

## Next Goals
* Integrate egui
* Room editor
* More rooms and entity types
* Dynamic (and improved) audio
* Improved room generation with better differentiation between two instances of any given room
* Update project to use wgpu or full Bevy engine
* More (currently out of scope) features as I learn from smaller proof-of-concept projects

## More Screenshots

![Screenshot 2](assets/screenshots/Screenshot2.png)

![Screenshot 3](assets/screenshots/Screenshot3.png)

![Screenshot 4](assets/screenshots/Screenshot4.png)

![Screenshot 5](assets/screenshots/Screenshot5.png)

![Screenshot 6](assets/screenshots/Screenshot6.png)
The mascot's drawings go here: `idle.png`, `working.png`, `hibernating.png` and `alert.png`, each RGBA, square and 256 px.

They are taken in when kiri is compiled. A state with no file keeps the drawing made in code (`src/mascot.rs`).

They are shown in their own colors, shrunk to the pixels of the screen: 20 px in the strip at the bottom and 96 px over the name on the start screen. All four on the same outline: one turns into another by fading in over it, and while an AI works the light `working.png` has and `idle.png` does not, that of the eyes, breathes over `idle.png`.

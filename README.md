# Blackjack Card Counter (Screen Live)

**Reads playing cards live from your screen, keeps the Hi-Lo count, and shows the basic strategy play for your own seat.**
A native desktop app for Windows and Linux (X11), written in Rust. Everything runs on your computer: no browser extension
and no account.

![Screen Live reading a seven-player blackjack table, with the count and the advice for seat 4](docs/images/live.png)

*The table in the screenshots is a simulator that uses play money.*

## Features

- **Live card recognition.** Watches a whole screen or just an area, and names every card it can read, including fanned
  and rotated cards. Uncertain cards get a yellow border.
- **Hands and splits.** Groups cards into hands, tells the dealer from the players, and keeps split hands together.
- **Hi-Lo counting.** Running count and count per remaining deck, with a cold-to-hot gauge and an optional sound when
  the table turns hot. The number of decks and the cut card position are configurable.
- **Advice for your seat only.** Mark the seats once, pick yours, and get hit, stand, double or split for your hands.
- **Bet suggestion.** Follows the count between your base bet and your maximum.
- **Saved tables.** Store the areas, seats and shoe settings of each table, and recall them in one click.
- **Basic strategy training.** Practise on random hands. The ones you miss come back later.
- **17 languages.** English, French, Chinese (simplified), Hindi, Spanish, Bengali, Portuguese, Russian, Indonesian,
  German, Italian, Dutch, Polish, Turkish, Vietnamese, Japanese and Korean.

Screen Live only watches and advises. It never clicks or places a bet.

![The basic strategy training window](docs/images/training.png)

## Getting started

There is no ready-made download yet, so you need to [build the app](#building). Then put two files in the same folder:

| System | App | Library |
|---|---|---|
| Windows | `screen-live.exe` | `onnxruntime.dll` |
| Linux (X11) | `screen-live` | `libonnxruntime.so` |

The library comes from the [ONNX Runtime releases](https://github.com/microsoft/onnxruntime/releases) (1.17 or newer).
The recognition models are built into the app.

1. **Choose what to watch.** Pick a screen, then drag on the preview to select the table.
2. **Mark the seats.** Click **Seats**, then click the cards of each seat in table order. Press Enter to finish.
3. **Pick your seat** in the right-hand panel. The advice appears once the dealer's card is read.
4. **Set the shoe and your bets** in **Settings**.
5. **Save the table** from the **Tables** menu to find this setup again later.

Keep the game window at the same place and size, and do not put Screen Live on top of the cards.

| Shortcut | Action |
|---|---|
| Space | Pause or resume |
| F11, or double-click | Full screen |
| Esc | Cancel the current selection |

You can also read a single image from the command line and get JSON back:

```bash
screen-live --analyze table.png
```

## How it works

1. **Capture:** DXGI desktop duplication on Windows, X11 on Linux.
2. **Recognition:** two small neural networks find and read the card corners. A separate reader handles the cards of
   filmed casino tables, and the symbols in the middle of a card are used as a cross-check.
3. **Tracking:** each card is followed while it stays on the table, even when it is briefly hidden, so that it is counted once.
4. **Blackjack:** cards become hands, then totals, count, advice and bet.

| Crate | Role |
|---|---|
| [`card-vision`](crates/card-vision) | Card recognition, tracking and grouping into hands |
| [`screen-capture`](crates/screen-capture) | Screens, areas and cursor |
| [`screen-live`](crates/screen-live) | The app: interface, counting, strategy and settings |

Measurements, design notes and all options are in the [technical documentation](docs/TECHNIQUE.md) (in French).

## Building

Everything, including the Windows app, builds from Linux or WSL. You need [Rust](https://rustup.rs), plus
[llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases) extracted in `~/.local/llvm-mingw` for the Windows app.

```bash
make windows   # dist/screen-live.exe
make linux     # dist/screen-live
make check     # formatting, lints and tests
```

## Limitations

- A card that is never read is not counted, so **the count can be off**. Small, blurred or covered cards are the hardest.
- The count changes the suggested bet, not the suggested play.
- The strategy assumes 4 to 8 decks, a dealer who stands on all 17s, and doubling allowed after a split.
- Wayland is not supported for live capture.
- Right-to-left languages such as Arabic are not available yet.

## Contributing

Ideas, bug reports and pull requests are welcome. Reviewing a translation or reporting a card that is misread already
helps a lot. See the [contribution guide](CONTRIBUTING.md) to get started.

## Responsible use

This project is meant for learning, practice and computer vision experiments. Many casinos, especially online, forbid
real-time assistance: using it there can get your account closed and your winnings withheld. Check the rules and the law
where you live. Even with a favourable count the edge is small, and you can lose for a long time. Never bet money you
cannot afford to lose.

## License

The code is released under the [MIT license](LICENSE). The Barlow fonts keep their own
[license](crates/screen-live/assets/fonts/OFL.txt).

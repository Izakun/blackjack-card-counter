# Contributing

Pull requests are welcome, whether they fix a typo, a translation, a bug or add a feature. English and French are both fine.

## Sending a pull request

1. Fork the repository and create a branch.
2. Make your change. Add a test when you fix a bug or change how something behaves.
3. Run `make check` (formatting, lints for Linux and Windows, tests). The
   [technical documentation](docs/TECHNIQUE.md) lists what it needs. If you cannot run it, open the pull request anyway:
   GitHub runs the checks too.
4. Open the pull request and say what it changes and why. For a change in the interface, add a screenshot.

For a large change, please open an issue first, so that we can agree on the approach before you spend time on it.

## Good places to start

- **Translations.** They have not been reviewed by native speakers yet. There is one file per language in
  [`crates/screen-live/src/lang`](crates/screen-live/src/lang), and a missing text does not compile.
- **Cards that are misread or missed.** Open an issue with a full-size screenshot and the cards you expected. Hide names,
  balances and anything else private first.
- **Items listed under Limitations** in the [README](README.md#limitations).

## Good to know

- Code comments are in French. Comments in English are fine in contributions.
- Screen Live watches and advises. Changes that make it click or place bets will not be accepted.
- By contributing, you agree that your work is released under the [MIT license](LICENSE).

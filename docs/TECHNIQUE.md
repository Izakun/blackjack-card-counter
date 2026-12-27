# Screen Live : documentation technique

Regarde en direct un écran ou une zone de l'écran, sous Windows ou Linux (session X11), et reconnaît les cartes
à jouer visibles.

## Utilisation

Livrer deux fichiers côte à côte : `screen-live.exe` (modèles intégrés) et `onnxruntime.dll`
(onnxruntime 1.17 ou plus récent ; testé avec 1.30 sous Windows et 1.32 sous Linux). Sous Linux : `screen-live` et
`libonnxruntime.so`, voir [Linux](#linux).

- **Regarder** : choisir un écran dans la liste, ou cliquer sur la petite carte des écrans (avec plusieurs
  écrans).
- **Tracer une zone** : glisser sur l'aperçu. La zone est enregistrée et devient la source.
- **Zone croupier** : deuxième zone, facultative, pour les tables qui montrent aussi les cartes du croupier à part. Tant
  qu'elle montre des cartes, elles remplacent la main du croupier lue sur la table. « Retirer » est dans le panneau.
- **Blackjack** : total de chaque main, et compte Hi-Lo des cartes sorties (`blackjack.rs`) : table chaude à partir de +2
  par jeu restant, froide à partir de −2. Le nombre de jeux du sabot est dans les réglages ; « Nouveau sabot » remet le
  compte à zéro et efface les cartes affichées. Quand la carte de coupe a dû sortir (au milieu ou aux 3/4, dans les
  réglages) et que la table reste vide 30 s, l'appli demande si le sabot a changé. Une carte jamais lue n'est pas comptée.
- **Signal « table chaude »** : un son, une fois par période chaude (réglages, avec un bouton « Écouter »). Sous Linux, il
  passe par `pw-play`, `paplay` ou `aplay`.
- **Slots** : « Placer les slots », puis un clic sur les cartes de chaque place, dans l'ordre des numéros de la table
  (7 au plus ; Entrée pour finir). Les mains s'appellent alors « Slot 1 », « Slot 4 »… À refaire si la fenêtre du jeu
  change de place ou de taille.
- **Tables** : enregistre sous un nom la zone de jeu, la zone croupier, les slots, « Mon slot », les jeux du sabot et la
  carte de coupe, pour les rappeler d'un clic. Rappeler une autre table remet le compte à zéro. Les positions sont
  celles de l'écran : la fenêtre du jeu doit être au même endroit et de la même taille qu'à l'enregistrement.
- **Conseil** (`advice.rs`) : choisir « Mon slot » dans le panneau. Le coup de la stratégie de base n'est donné que pour
  les mains de cette place, quand la carte du croupier est lue. Le compte ne change pas le coup conseillé.
- **Prochaine mise** : la mise de base jusqu'à +2 par jeu restant, doublée à +3, triplée à +4…, sans dépasser la mise
  maximale (réglages). L'avantage reste faible même table chaude : on peut perdre longtemps.
- **Entraînement** : des mains tirées au hasard, indépendantes de l'écran regardé, pour apprendre la stratégie de base
  (`strategy.rs` : 4 à 8 jeux, le croupier reste sur 17, doubler après un split). Une main ratée revient plus tard.
- **Reconnaître les cartes** : cadres et noms sur l'aperçu ; à droite, les mains, en affichage **Normal** (grandes
  cartes) ou **Compact** (une ligne par main). Une carte bordée de jaune est à vérifier (moins de 80 % de confiance).
- **Réglages** : images par seconde (30 par défaut), jeux du sabot, mode précis, curseur, cadre rouge, premier plan, invisibilité aux captures.
- **Langues** : français, anglais, chinois simplifié, hindi, espagnol, bengali, portugais, russe, indonésien, allemand, italien, néerlandais, polonais, turc, vietnamien, japonais, coréen. Celle du système au départ, puis au choix dans Réglages (`--lang en` pour un essai). Un fichier par langue dans `crates/screen-live/src/lang/`. Sous Linux, le chinois, le japonais, le coréen, le hindi et le bengali demandent leurs polices (paquets Noto).
- Interface sombre ; dans une fenêtre étroite, libellés courts et actions rares dans le menu Réglages.
- La position et la taille de la fenêtre sont retenues d'une session à l'autre.
- **Mode précis** (dans les réglages) : image aussi penchée et découpée. Plus lent ; pour les photos de biais et les petites cartes.
- Raccourcis : F11 ou double-clic pour le plein écran, Espace pour la pause, Échap pour annuler un tracé.
- La fenêtre est visible des outils de capture et des partages d'écran. Dans l'image regardée, l'appli la remplace par
  un aplat gris (pas d'effet miroir) : ne pas la poser sur les cartes. Sous Windows, le réglage « Invisible aux captures
  d'écran » la cache à tous les logiciels ; l'appli voit alors ce qui est dessous.
- Les réglages sont dans `%APPDATA%\ScreenLive\config\settings.json`, les captures dans `Images\ScreenLive`.

En ligne de commande, sans fenêtre :

```
screen-live.exe --analyze table.png [--precise]
```

écrit les cartes reconnues en JSON.

Mesure de la capture : `screen-live.exe --bench-capture` (écran principal et zone 800 × 600).

Options de test de l'interface (les réglages de l'utilisateur ne sont alors pas modifiés) :

```
screen-live.exe --image table.png [--size 1300x780] [--screenshot fenetre.png]
```

`--image` regarde un fichier au lieu de l'écran ; `--screenshot` enregistre une capture de la fenêtre une fois
deux analyses faites, puis ferme l'appli.

## Linux

`make linux` produit `dist/screen-live`. La capture demande une session **X11** ; sous Wayland, l'appli le signale
et ne capture rien (`--image` et `--analyze` fonctionnent quand même). Différences avec Windows :

- X11 ne sait pas rendre une fenêtre invisible aux captures. L'option « Masquer cette fenêtre dans l'aperçu »
  remplace la fenêtre de l'appli par un aplat gris dans l'image regardée : pas d'effet miroir, mais ce qui est
  dessous n'est pas vu, et les autres logiciels de capture voient la fenêtre. Placez-la à côté des cartes.
- Capture mesurée sur un écran 1920 × 1200 : 25 à 35 ms pour l'écran entier, 3 à 7 ms pour une zone 800 × 600.
- Pas de carte graphique (DirectML est propre à Windows) : le calcul reste sur le processeur.
- Réglages dans `~/.config/screenlive/settings.json`.

## Performances

Mesurées sous Windows (Intel i7-1360P, Iris Xe) :

| | Temps |
|---|---|
| Capture de l'écran entier (duplication DXGI) | 2,6 ms (GDI : 33 ms) |
| Capture d'une zone 800 × 600 | 0,7 ms (GDI : 17 ms) |
| Reconnaissance, table 1280 × 720 | 1,1 à 1,9 s, selon que le détecteur trouve des coins ou non |

- La capture passe par la duplication d'écran DXGI (copie par la carte graphique) ; GDI prend le relais pour les
  écrans tournés et après un verrouillage de session.
- Le balayage du papier (lecture des coins que le détecteur rate) est la plus grosse part de la reconnaissance :
  vignettes préparées sur tous les cœurs, une seule vue au tri rapide, points d'essai espacés d'un 2,4e de coin.
- Une image inchangée n'est analysée que deux fois (sauf carte de casino encore incertaine).
- Réglages → « Détecteur sur la carte graphique » : DirectML, gain modeste (détecteur 190 → 120 ms). Il faut la
  version DirectML d'onnxruntime (`onnxruntime.dll` et `DirectML.dll` des paquets nuget
  `Microsoft.ML.OnnxRuntime.DirectML` et `Microsoft.AI.DirectML`). Le lecteur reste sur le processeur, plus rapide
  pour ses milliers de petites vignettes.

## Organisation

| Crate | Rôle |
|---|---|
| `crates/card-vision` | Reconnaissance des cartes sur une image. Ne dépend ni de l'écran ni de l'interface. |
| `crates/screen-capture` | Liste des écrans, capture d'une zone du bureau, position du curseur. |
| `crates/screen-live` | L'application : interface egui, threads de capture et de reconnaissance, réglages. |

`card-vision`, en trois étages :

1. `finder` : `cards.onnx` repère les coins de cartes, l'image vue à plusieurs échelles.
2. `reader` : `corners.onnx` relit chaque coin dans plusieurs sens. `sweep` lui fait aussi balayer le papier,
   pour les coins que le détecteur rate (cartes dessinées, petites cartes).
3. `assembly` : les coins de même nom et proches forment une carte. En direct, une carte incertaine doit être
   vue deux fois au même endroit.
4. `outline`, `pips`, `crosscheck` : lecture par les symboles du centre. Les cartes entières et isolées sont
   repérées par leur contour (zone de papier en forme de carte, perspective comprise), redressées, et leurs
   symboles comptés et placés (as à 10, ou figure), couleur d'après la teinte et la forme. Avec l'index : accord,
   la carte est plus sûre ; désaccord net sur une carte de l'as au 10, les symboles l'emportent (sauf index sûr à
   97 % et plus) ; carte sans index lisible, elle est ajoutée.
5. `framing` : cartes collées à d'autres (éventails). Leurs deux index opposés donnent la taille, l'angle et le
   centre de la carte ; le contour est ensuite recalé sur les bords visibles de l'image (taille, perspective,
   angle). Règles plus prudentes : correction seulement d'un index sous 90 % par des symboles sûrs à 85 %, jamais
   de carte ajoutée, pas de pénalité figure / chiffres (une carte du dessous peut être en partie couverte).

Avant ces étages, `casino` cherche les cartes des tables de casino filmées en direct (index en haut à gauche, couleur
en haut à droite, les mêmes tête-bêche en bas), que les modèles ne savent pas lire. Il compare chaque signe à des
dessins tirés d'une vingtaine de polices (`models/glyphs.bin`, écrit par `tools/make_glyphs.py`), en 0,1 à 0,3 s. Une
hauteur qui devance nettement toutes les autres suffit : une police inconnue passe donc le plus souvent. Dès qu'une telle
carte est vue, lui seul sert jusqu'au changement de source. Mesuré sur les cartes fabriquées par `tools/make_casino.py` :
toutes lues à partir de 35 pixels de haut, avec des erreurs à 28 pixels. Les cartes des places de côté, tournées et
cisaillées par la perspective, sont lues en redressant chaque signe selon 23 points de vue.

En direct, `tracker` garde chaque carte tant qu'elle est sur la table, même cachée par une main ou une autre carte ; elle
est retirée si le tapis reste visible à sa place pendant 1,5 s, si plus aucune carte n'est lisible pendant 2,5 s (donne
ramassée), ou si elle reste cachée trop longtemps (6 s sous une main). Ses lectures s'additionnent, et la scène est relue
toutes les 0,4 s, même immobile, tant qu'une carte est sous 80 % de confiance.

`hands` réunit ensuite ces cartes en mains : la rangée du haut, nettement séparée des autres, est celle du croupier ;
les cartes qui se chevauchent ou se touchent (espace entre leurs bords) sont celles d'un même joueur, numéroté de droite
à gauche. Après un split, ses mains
sont séparées : chacune est un escalier aligné, parallèle à l'autre. Si aucune carte du croupier
n'est lue, aucune main ne porte son nom.

Les modèles passent par le trait `Model` : les étages se testent avec de faux modèles, sans onnxruntime.
onnxruntime est chargé à l'exécution (`load-dynamic`) : la version DirectML (carte graphique) pourra
remplacer la version processeur sans recompiler.

`screen-live` : `app.rs` garde l'état et fait suivre les réglages aux threads (`capture.rs`, `detection.rs`).
Chaque partie de l'écran est dans `ui/` ; ce qui dépend de Windows est dans `platform.rs`.

## Développement

Tout se fait depuis WSL ou Linux, y compris l'exécutable Windows.

Pré-requis, dans le dossier utilisateur, sans droits administrateur :

```bash
curl -sSf https://sh.rustup.rs | sh -s -- -y        # Rust ; la cible Windows vient de rust-toolchain.toml
# llvm-mingw (lien de l'exécutable Windows), dans ~/.local/llvm-mingw :
#   https://github.com/mstorsjo/llvm-mingw/releases  →  llvm-mingw-*-ucrt-ubuntu-*-x86_64.tar.xz
# onnxruntime pour Linux (tests), dans ~/.local/onnxruntime :
#   https://github.com/microsoft/onnxruntime/releases  →  onnxruntime-linux-x64-*.tgz
cargo install --locked cargo-deny                   # contrôle des dépendances
```

Commandes :

```bash
make check     # formatage, clippy (Linux et Windows, avertissements = erreurs), tests
make windows   # dist/screen-live.exe ; ORT_WINDOWS=…/onnxruntime.dll pour le copier à côté
make linux     # dist/screen-live, avec libonnxruntime.so s'il est dans ~/.local/onnxruntime
make deny      # licences, failles connues (RustSec), sources des dépendances
make fmt       # reformate le code
```

Qualité :

- clippy `pedantic` pour tout le workspace (`[workspace.lints]` de `Cargo.toml`), plus `unwrap_used`,
  `expect_used`, et un commentaire `// SAFETY:` obligatoire devant chaque bloc `unsafe` (seulement dans
  `platform.rs`, `cursor.rs` et `dxgi.rs`, pour les appels Windows).
- Tests unitaires à côté du code (`#[cfg(test)]`). Tests de bout en bout dans `crates/card-vision/tests` :
  `recognition.rs` compare à la version Python (scènes de `tools/make_fixtures.py`) ; `scenes.rs` mesure la
  lecture par les symboles sur des tables fabriquées par `tools/make_scenes.py` (styles de cartes, tapis,
  perspective, éclairage, flou, éventails, index masqués), dont on connaît chaque carte.
- `cargo run --release -p card-vision --example inspect_outlines -- image.png sortie.png` montre les contours
  de cartes trouvés et la lecture de leurs symboles.
- `ORT_DYLIB_PATH=… cargo run --release -p card-vision --example inspect_frames -- image.png sortie.png` montre
  la reconnaissance complète : contours du papier (cyan) et déduits des index (jaune), lecture des symboles.
- La CI (`.github/workflows/ci.yml`) refait tout cela à chaque envoi et produit l'exécutable Windows.

## Limites connues

- **Poste protégé par CrowdStrike Falcon** : les programmes non signés compilés sous Windows peuvent être
  bloqués. Pour diffuser l'exécutable, il faudra le signer (certificat de signature de code) ou le faire
  autoriser par la sécurité informatique.
- Une zone à cheval sur deux écrans est limitée à celui qui en contient la plus grande part.
- Différences avec la version Python : la zone se trace sur l'aperçu, plus sur un bureau figé. La petite
  carte des écrans remplace le bouton « Identifier les écrans ». L'option « Tous les écrans » n'existe plus.

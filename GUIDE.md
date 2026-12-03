# Guide d'utilisation

Streamdeck est un « Stream Deck » logiciel : une grille de touches qui jouent des sons,
ouvrent des applis, lancent des scripts, pilotent OBS…

L'interface est en anglais par défaut : **Settings → General → Language → Français**.

## La fenêtre

- En haut à droite : **crayon** (mode Édition), **engrenage** (Réglages), **croix** (fermer).
- En bas : **Stop** (coupe tous les sons), ce qui joue, et le volume général.
- La touche **Accueil** (maison) ramène à la première page ; elle est optionnelle
  (Réglages → Grille et raccourcis), comme la touche **Retour** des sous-menus.
- On peut garder la fenêtre au-dessus des autres : Réglages → Général (« Toujours au premier plan »).

## Configurer une touche

1. Cliquez le **crayon** pour passer en mode Édition.
2. Cliquez une touche : l'éditeur s'ouvre. Le **nom affiché** est tout en haut.
3. Choisissez le type, réglez-le, puis **Sauver**. Recliquez le crayon pour revenir au jeu.

En mode Édition, on peut aussi **glisser une touche** sur une autre pour les échanger, et
**déposer des fichiers** depuis l'Explorateur : un son crée une touche Son, un raccourci,
un programme ou un dossier crée une touche Application.

| Type | Ce que fait la touche |
|------|-----------------------|
| Vide | Rien (le nom est effacé) |
| Son | Joue un son de la bibliothèque. Options : volume, boucle, fondus, et ce que fait un nouvel appui (relancer, arrêter, superposer) |
| Dossier | Ouvre un sous-menu (une nouvelle page de touches) |
| Script | Lance un fichier PowerShell, CMD, Bash, Python ou un programme |
| Alarme | Sonne à une heure donnée ou après un minuteur |
| Application | Ouvre une appli (liste du menu Démarrer, avec recherche), un site, un fichier ou un dossier. Peut ramener la fenêtre devant si l'appli est déjà ouverte |
| OBS | Change de scène, coupe le micro, affiche une source, lance le live ou l'enregistrement… (voir plus bas) |

**Apparence** : une couleur (avec transparence) et une icône, ou une image
(fichier, bibliothèque d'images ou adresse web).

## Les sons

Réglages → **Sons et images** :

- **Bibliothèque de sons** : importer, écouter, supprimer.
- **Enregistrer** : depuis le micro ou depuis ce que joue le PC.
- **Découper un fichier** : ne garder qu'un extrait.
- **Depuis une adresse web** : récupérer le son d'une vidéo (YouTube…) et en garder un extrait.

Les sons importés sont mis au même volume (normalisation, réglable dans Réglages → Sons et images).

**Audio** : choix de la sortie, et d'une **deuxième sortie** qui joue les mêmes sons
(par exemple le casque et une sortie virtuelle pour Discord).

## Raccourcis clavier

Réglages → **Grille et raccourcis**. Chaque touche de la grille a une lettre (A Z E R T / Q S D F G /
W X C V B…), modifiable dans l'éditeur de touche. Les **raccourcis globaux** marchent même
quand la fenêtre n'est pas au premier plan (avec une combinaison comme Ctrl + Alt).

## Profils

Réglages → **Profils et sauvegarde** crée, renomme et supprime les profils. Dès qu'il y en a plusieurs,
le nom du profil apparaît en haut de la fenêtre : un clic dessus change de profil.
Chaque profil a ses propres touches et ses propres réglages (taille de grille, audio,
raccourcis, fenêtre…).

## OBS

Dans OBS (version 28 ou plus) : **Outils → Paramètres du serveur WebSocket → Activer le
serveur WebSocket**. Recopiez le port et le mot de passe dans Réglages → **OBS**, puis
**Tester la connexion**. L'éditeur de touche OBS propose alors vos scènes et sources.

## Sauvegarde

Réglages → **Profils et sauvegarde**, partie Sauvegarde :

- **Exporter** le deck (un profil ou tous) dans un fichier `.sdeck`, avec ses sons et images ;
- **Importer** un `.sdeck` : l'ajouter à vos profils, ou remplacer vos profils ;
- ouvrir le dossier des données.

Une copie de sécurité de la base est faite chaque jour (les 7 dernières sont gardées).

## Où sont mes données ?

| Version | Dossier |
|---------|---------|
| Installée | `%APPDATA%\Streamdeck` |
| Portable | le dossier du programme (fichier `portable.txt`) |

On y trouve `soundboard.db` (touches et réglages), `assets/sounds`, `assets/images`,
`backups`, `logs`. Réglages → Profils et sauvegarde affiche le dossier utilisé.

## Dépannage

| Problème | Solution |
|----------|----------|
| Le son n'est pas mis au même volume, la découpe ne marche pas | ffmpeg manque : il doit être dans `tools/ffmpeg/` à côté du programme |
| « Depuis une adresse web » échoue | Mettre yt-dlp à jour : Réglages → Sons et images |
| Une touche Application n'ouvre rien | L'appli a été désinstallée ou déplacée : rechoisissez-la |
| OBS ne répond pas | OBS doit être ouvert, avec le serveur WebSocket activé |
| « Windows a protégé votre ordinateur » | Le programme n'est pas signé : « Informations complémentaires » → « Exécuter quand même » |

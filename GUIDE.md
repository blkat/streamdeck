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
2. Cliquez une touche : l'éditeur s'ouvre à droite de la grille, qui reste visible. La touche
   modifiée est entourée et montre vos changements en direct ; cliquez une autre touche pour
   passer à elle (sans Sauver, les changements de la précédente sont abandonnés).
3. Choisissez ce que fait la touche (en haut : Son, Dossier, Lancer, OBS, Alarme, Clavier, Écran, Multi), réglez-la
   dans l'onglet **Action**, puis le nom, la couleur, l'icône ou l'image et la lettre du clavier
   dans l'onglet **Apparence**. **Sauver** enregistre ; **Vider la touche** la remet à zéro.
   Recliquez le crayon pour revenir au jeu.

En mode Édition, on peut aussi **glisser une touche** sur une autre pour les échanger, et
**déposer des fichiers** depuis l'Explorateur : un son crée une touche Son, un raccourci,
un programme ou un dossier crée une touche Application.

| Type | Ce que fait la touche |
|------|-----------------------|
| Son | Joue un son de la bibliothèque. Options : volume, boucle, fondus, et ce que fait un nouvel appui (relancer, arrêter, superposer) |
| Dossier | Ouvre un sous-menu (une nouvelle page de touches) |
| Lancer → Script | Lance un fichier PowerShell, CMD, Bash, Python ou un programme |
| Alarme | Sonne à une heure donnée (« À une heure ») ou après un minuteur |
| Lancer → Appli, site ou fichier | Ouvre une appli (liste du menu Démarrer, avec recherche), un site, un fichier ou un dossier. Peut ramener la fenêtre devant si l'appli est déjà ouverte |
| OBS | Change de scène, coupe le micro, affiche une source, lance le live ou l'enregistrement… (voir plus bas) |
| Clavier → Raccourci | Envoie une combinaison de touches (Ctrl, Maj, Alt, Win + une touche) |
| Clavier → Touche multimédia | Lecture / pause, piste suivante ou précédente, volume : pilote Spotify, Deezer, YouTube dans le navigateur… même en arrière-plan |
| Clavier → Texte | Tape un texte (message de chat, signature…), avec Entrée à la fin si on veut |
| Écran | Affiche un texte par-dessus tout l'écran (jeu, vidéo…), sans fond, quelques secondes : position, taille, couleur, durée. Un nouvel appui le masque |
| Multi | Enchaîne des étapes dans l'ordre : jouer un son, raccourci, touche multimédia, texte, ouvrir une appli ou un site, action OBS, attendre |

Les touches Clavier et Texte agissent sur la fenêtre utilisée juste avant de cliquer dans
Streamdeck ; depuis le téléphone ou un raccourci global, sur la fenêtre au premier plan.
Une appli lancée en administrateur refuse les touches envoyées par un programme ordinaire.

**Apparence** : le nom (vide : selon Réglages → Grille et raccourcis → « Touches sans nom »), une
couleur (avec transparence) et une icône, ou une image (fichier, bibliothèque d'images ou
adresse web), et la lettre du clavier qui déclenche la touche. **Afficher un nom sur la touche**
désactivé : ni nom ni bandeau, seulement l'image ou l'icône.

Sur la grille, une touche minuteur armée affiche le temps restant ; les touches OBS montrent l'état
d'OBS : scène en cours (bordure verte), micro coupé (MUET), live (LIVE), enregistrement (REC).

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

Pour un message à vos spectateurs, ajoutez dans votre scène OBS une source **Texte** (par
exemple « Message »), puis une touche OBS → **Changer le texte d'une source Texte**.

## Utiliser son téléphone

Le téléphone affiche vos touches et les déclenche sur le PC : les sons sortent du PC.
Rien à installer sur le téléphone, son navigateur suffit.

1. Réglages → **Téléphone** : activez **Télécommande téléphone**.
2. La première fois, Windows demande si Streamdeck peut utiliser le réseau : cochez aussi
   **réseaux publics** (le partage de connexion et le câble USB comptent comme publics), puis
   **Autoriser**.
3. Reliez le téléphone au PC, au choix :
   - **même Wi-Fi** (ou PC branché en câble sur la même box) ;
   - **partage de connexion du téléphone** : activez le point d'accès sur le téléphone et
     connectez le PC à ce Wi-Fi. Pas besoin d'Internet ni de box ;
   - **câble USB** (Android) : branchez le téléphone, puis Paramètres du téléphone →
     Réseau / Connexions → Partage de connexion → **Partage de connexion USB**.
4. Scannez le QR code avec l'appareil photo du téléphone : les touches s'ouvrent.
   S'il y a plusieurs connexions, choisissez dans la liste celle qu'utilise le téléphone.

Sur le téléphone : touchez le chemin en haut pour remonter dans les dossiers, ■ arrête les
sons, ⛶ passe en plein écran. Tournez le téléphone en paysage pour de plus grandes touches.
Les changements faits sur le PC apparaissent tout seuls.

- **Révoquer** (Réglages → Téléphone) change la clé secrète : les téléphones qui ont scanné
  l'ancien QR code n'ont plus accès.
- Avec le partage de connexion, Windows peut se servir du forfait du téléphone pour ses
  mises à jour : Paramètres Windows → Réseau et Internet → ce Wi-Fi (ou cette connexion
  Ethernet pour le câble USB) → **Connexion limitée**. Streamdeck, lui, ne consomme pas de
  données mobiles : tout reste entre le téléphone et le PC.
- Si l'adresse du PC change (autre réseau, câble rebranché), rescannez le QR code.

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
| Une touche Clavier ou Texte n'a aucun effet | Cliquer d'abord dans la fenêtre visée, puis la touche. Une appli lancée en administrateur (certains jeux, le Gestionnaire des tâches) refuse les touches envoyées par Streamdeck |
| Le texte d'une touche Écran n'apparaît pas dans un jeu | Passer le jeu en « plein écran fenêtré » (ou « sans bordure ») : en plein écran exclusif, le jeu passe devant |
| Les touches OBS n'affichent pas LIVE, MUET… | OBS doit être ouvert et joignable (Réglages → OBS → Tester la connexion) ; le nom de la scène ou de l'entrée doit être exactement celui d'OBS |
| Le téléphone affiche « Connexion perdue » | PC allumé, Streamdeck ouvert, téléphone toujours relié au PC ; autoriser Streamdeck dans le pare-feu Windows (réseaux publics compris) ; sur un Wi-Fi d'hôtel ou public, utiliser le partage de connexion du téléphone |
| Le téléphone affiche « Accès refusé » | Le QR code a été révoqué : rescannez celui de Réglages → Téléphone |
| « Windows a protégé votre ordinateur » | Le programme n'est pas signé : « Informations complémentaires » → « Exécuter quand même » |
| Signaler un problème | Joindre le fichier du jour du dossier `logs` (Réglages → Profils et sauvegarde → ouvrir le dossier des données) : il note ce que fait l'appli et les erreurs. Les 14 derniers jours sont gardés |

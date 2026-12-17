# Oreillette 0.3 · essai local

## Coaching dans le client MCP

Connecter le binaire signé avec l’argument mcp dans un client compatible stdio. Utiliser le prompt oreillette avec le brief ou demander « Lance Oreillette en mode client et aide-moi à négocier ». Confirmer le consentement à la capture et au partage des paroles avec ce client. Le client appelle start avec coach="client". Aucun serveur génératif à démarrer dans ce mode.

Le client rappelle wait_next avec session_id et cursor. Chaque requête rend la main dès qu’une piste produit du texte ou au bout de cinq secondes au maximum. Le client réévalue la conversation, peut appeler show_hint avec session_id, cursor et text, puis relance wait_next. Le délai entre deux analyses dépend aussi du temps de réponse du client. Le panneau accepte une ligne de trois à sept mots, au plus 52 caractères, pendant quatre secondes. Une nouvelle transcription invalide le conseil précédent. Le mode discret masque les bulles, mais les lectures MCP continuent.

Le modèle et les quotas sont ceux du client. Celui-ci peut demander confirmation ou interrompre son tour. En cas d’interruption, la capture continue et le menu indique l’attente du client après 35 secondes. Demander une reprise via status et wait_next avec le dernier curseur. Pour terminer, demander « Arrête Oreillette » ou cliquer sur Arrêter. Le mode local décrit plus bas reste facultatif.

## Préparer le Mac

Depuis cette version du dépôt sur Apple Silicon, macOS 15+, avec Xcode (Swift 6.2+), Rust stable et une identité Apple Development déjà configurée, exécuter les commandes suivantes. Le premier build récupère les dépendances Rust et Swift. Le bundle reste dans target.

```sh
make check
make bundle
BIN="$PWD/target/Oreillette.app/Contents/MacOS/oreillette"
"$BIN" model list
```

Si Parakeet manque, lancer explicitement `"$BIN" setup` pour récupérer les 483 Mo et vérifier les empreintes. La recherche essaie Oreillette, FluidAudio puis Hugging Face. OREILLETTE_MODEL_PATH impose un répertoire exclusif.

## Fournisseur facultatif pour le mode local

Exemple avec llama.cpp et un modèle Instruct GGUF local. Installer le serveur via `brew install llama.cpp` si nécessaire. Placer le GGUF choisi dans le chemin indiqué ou adapter la commande. Vérifier la licence et désactiver toute remontée de données du fournisseur.

```sh
llama-server -m "$HOME/Models/coach.gguf" --alias coach --host 127.0.0.1 --port 8080 -c 8192
```

Dans un autre terminal à la racine du dépôt, configurer le processus MCP. Reporter ces valeurs dans son environnement si le client est graphique.

```sh
BIN="$PWD/target/Oreillette.app/Contents/MacOS/oreillette"
export OREILLETTE_LANGUAGE=fr
export OREILLETTE_COACH=local
export OREILLETTE_COACH_MODEL=coach
export OREILLETTE_COACH_URL=http://127.0.0.1:8080/v1/chat/completions
export OREILLETTE_COACH_TIMEOUT_MS=1500
```

Le mode de session prime sur l’environnement puis sur la case « Coach local au prochain démarrage ». Omettre OREILLETTE_COACH pour laisser la main au menu. La case mémorise uniquement le mode. Le modèle reste obligatoire. L’adresse et le modèle proviennent exclusivement de la configuration locale. Le binaire système curl évite une dépendance réseau, accepte uniquement HTTP sur IP de bouclage littérale avec port et chemin fixe, sans proxy, redirection ni fichier de configuration. Corps transmis sur stdin, réponses limitées à 64 Kio. Une requête à vide vérifie le contrat JSON avant activation. Après erreur, nouvelle sonde après 30 s. Délai configurable de 100 à 10 000 ms.

## Essai sans capture

```sh
"$BIN" replay --input tests/fixtures/meeting.jsonl --clock virtual --provider fixture
node tests/demo.mjs
python3 tests/coach.py
"$BIN" replay --input tests/fixtures/meeting.jsonl --clock real --provider local --brief "Vérifier les hypothèses commerciales et répondre précisément."
```

Les deux tests MCP utilisent le bundle signé et un journal de démonstration séparé. Le test Python ouvre un serveur simulé temporaire sur la boucle locale. Le premier rejeu fonctionne hors ligne. Le dernier dure environ 26 minutes et transmet les phrases synthétiques au fournisseur configuré. Les événements ne contiennent ni paroles ni conseils. Le mode réel ignore les réponses simulées et échoue si aucun conseil ne passe. Le rejeu évalue les segments à leur arrivée. Le test Python exerce aussi le déclenchement entre deux segments.

## Réunion avec consentement

Obtenir l’accord de tous à chaque réunion avant d’exécuter la commande suivante. Autoriser le microphone et le son système dans macOS. Les confirmations propres au client restent possibles.

```sh
call_oreillette() {
  printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":$1}" | "$BIN" mcp
}
call_oreillette '{"name":"start","arguments":{"title":"Essai","consent_confirmed":true,"brief":"Répondre sur le budget et sa validation.","glossary":["Stripe","ROAS"]}}'
call_oreillette '{"name":"status","arguments":{}}'
```

Chaque commande ferme le client. Vérifier que coach.state passe de checking à active. Si unavailable, consulter last_error. Un nouvel appel start pendant la réunion conserve la session. Pour revenir à la transcription seule, arrêter via le menu, puis définir `export OREILLETTE_COACH=off` avant la prochaine réunion ou transmettre `"coach":"off"` dans start.

Demander le budget et son approbateur, digresser plus de 12 s, puis donner les deux réponses. Essayer casque et haut-parleurs. Le menu sélectionne l’écran. Ctrl+Option+O active le mode discret si le raccourci est disponible. Tester le partage Meet par fenêtre puis par écran avec un interlocuteur consentant. Le panneau peut être visible dans un partage. Masquer avant de partager. Le mode discret suspend les requêtes et efface le contexte du coach. Pause coupe les deux sources. Arrêter finalise le journal.

Le flux distant contient tout le son système. Une activité sonore peut retarder la pause. Une alerte dans la barre des menus invite à prolonger après 120 s sans première activité ou 90 s d’inactivité distante. Sans réponse, pause après 30 s puis arrêt après 60 s supplémentaires. Une pause manuelle attend une reprise explicite. Le mode présentation remplace le seuil de silence par une limite de 1 800 s. Les suffixes FIRST_S, IDLE_S, GRACE_S, FINISH_S et PRESENT_S après OREILLETTE_COACH_ règlent ces durées.

Le coach traite les 60 dernières secondes (64 segments maximum), une question et jusqu’à 12 repères. Le journal JSONL demeure sur le Mac après l’arrêt. Les outils read et wait_next exposent les paroles au client qui les demande. Le fournisseur local reçoit le brief et les extraits, et peut appliquer sa propre journalisation. Aucune garantie de confidentialité pour un fournisseur tiers. La mémoire du coach disparaît avec la session.

[Résultats et limites](validation-0.3.md)

## Vérifier la continuité pendant une heure

En mode client, les réponses de start, status et wait_next pendant le suivi fournissent un champ next avec le nom de l’outil et ses arguments. Une réponse vide conserve le curseur. Après show_hint, un refus récupérable comme un conseil trop tardif permet aussi de reprendre la lecture. L’état stopped termine la boucle. Le champ next est une indication applicative que le client reste libre d’ignorer.

Depuis la racine, sans autre session de démo active, lancer `make bundle && caffeinate -i python3 tests/hour.py`. Pendant une heure réelle, le même processus MCP traite 120 séquences synthétiques de trois segments. Trois bulles de test apparaissent. Le script suit next, contrôle chaque identifiant, échoue si deux réponses sont espacées de douze secondes ou plus et vérifie le journal à l’arrêt automatique. Aucun micro ni fournisseur génératif. Les autres tests de démo partagent cette session et doivent être exécutés séparément.

Pour un essai avec un client desktop compatible stdio, déclarer temporairement le binaire du bundle de test sous un nom distinct avec l’argument demo-mcp et OREILLETTE_DEMO_HOUR=1 dans son environnement. Choisir uniquement ce serveur de démonstration. Demander une fois le suivi de la réunion fictive en mode client. Vérifier le nombre d’appels spontanés, le dernier curseur et les demandes d’autorisation. Une relance manuelle invalide le test de continuité. Un test avec le script ne prédit pas les décisions du client desktop.

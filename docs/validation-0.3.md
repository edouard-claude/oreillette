# Revue et validation de la 0.3

Base c84260d, MacBook Air Apple M2, macOS 27.2, 16 décembre 2026. Les scénarios sont synthétiques. Aucun enregistrement de la conversation initiale n’a été utilisé.

## Décisions de revue

1. La livraison MCP espace les réponses non vides de huit secondes et dépend du client. Le processus de capture déclenche maintenant ses propres décisions après écriture du segment. Une seule inférence tourne à la fois. Les nouvelles paroles remplacent le contexte en attente et invalident une réponse ancienne. Le curseur de lecture reste indépendant.
2. Une réponse longue pouvait attendre quinze secondes avant segmentation. Le profil local limite les blocs à cinq secondes. Le panneau s’efface au prochain segment significatif, même si celui-ci prolonge la digression. Ce compromis peut retirer un conseil trop tôt. Le délai de douze secondes commence au début de la réponse détectée. Le modèle juge la digression et les dimensions encore ouvertes. La segmentation des questions composées et la sélection des souvenirs sont heuristiques.
3. Le son global ne fournit aucun événement fiable de fin d’appel. Les seuils servent à suspendre la capture après avertissement. Un autre son système peut prolonger la réunion. La suppression de la recherche dans Spokenly est testée séparément de la cause de la fenêtre macOS, encore inconnue.

## Résultats

| Vérification | Résultat |
| --- | --- |
| make check | 16 tests unitaires et un test de rejeu réussis |
| cargo clippy --all-targets --all-features -- -D warnings | Réussi |
| make bundle | Signature et vérification stricte réussies dans target |
| model list | Parakeet v3 FluidAudio validé, 483 105 645 octets |
| node tests/demo.mjs | Consentement, lectures multipartites, curseur, arrêt, lecture après arrêt réussis |
| python3 tests/coach.py | Client fermé, curseur à zéro, panneau déclaré visible par AppKit puis masqué avant expiration, démarrage répété et double arrêt réussis. Second démarrage sans modèle, pause automatique et arrêt vérifiés |
| Rejeu virtuel | 26 segments, neuf conseils aux instants attendus pour dix repères dont une double question sans affichage immédiat. Dix silences, un retard et une indisponibilité. Les fragments ignorés ne lancent aucune décision |
| Deux heures virtuelles | 7 200 segments successifs contrôlés dans la politique avec activité distante, sans lecteur, contexte borné. Ce test exclut les périphériques, le stockage et le fournisseur |

Sur un passage signé avec HTTP simulé, le seuil a été atteint à 15,022 s et AppKit a déclaré le panneau visible à 15,100 s. Écart de 78 ms sur un seul affichage. Aucune inférence générative ni transcription audio dans cet essai. Les quantiles du rejeu virtuel ne mesurent pas la vitesse du Mac.

En session, status.coach.last_trace expose les temps monotones relatifs et latency les p50 et p95 des 360 derniers affichages observés au maximum. Les temps audio viennent du compteur d’échantillons et peuvent dériver après une reconnexion. La visibilité AppKit ne mesure pas le rafraîchissement physique. Le chronométrage des recentrages prend le plus tardif du seuil et du dernier indice audio.

## À valider

Aucun modèle génératif local chargé. Modèle, quantification, p95 réel inférieur à deux secondes, couverture de 80 % et taux de conseils inutiles inférieur à 10 % restent à mesurer. Les réponses prédéfinies ne permettent aucune estimation de pertinence. Annoter chaque conseil réel, compter les doublons et retards comme inutiles et refuser un essai sans affichage.

Aucun appel réel ni essai audio longue durée. Vérifier avec un interlocuteur consentant la qualité des deux pistes, les échos, les permissions, la pause et reprise physiques, la perte du modèle en cours de réunion, les écrans, la position caméra, le plein écran, le raccourci et le partage Meet. Aucun remplacement de l’application installée ni publication.

## Continuité du client MCP sur 60 minutes réelles

La démo rejoue une question, une digression et une réponse toutes les 30 secondes, soit 360 segments. Le serveur coupe la démo à 3 600 secondes. Aucun microphone, aucune capture du son système, aucun appel facturé à une API générative par Oreillette. Chaque lecteur a sa propre session. Les instructions de poursuite de next sont explicites et le serveur ne relance aucun client.

Le client automatisé tests/hour.py a terminé avec un seul processus MCP, 841 appels wait_next, 481 résultats vides, 360 identifiants consécutifs, trois conseils acceptés et un intervalle maximal de 5,12 s entre réponses. Le temps entre la réponse de start et la réception de stopped était de 3 599,83 s. Le script a contrôlé le nombre de lignes après fermeture.

ChatGPT Desktop en mode Codex (GPT-6.3 Astra) a suivi les 3 600,079 secondes en un seul tour, avec un seul processus MCP et sans intervention. Le message initial demandait explicitement de suivre next jusqu’à l’arrêt automatique et de tenter une seule bulle. Les 595 appels wait_next ont abouti, avec 236 curseurs inchangés, un intervalle médian de 5,69 s et un maximum de 13,53 s entre réponses. Le dernier curseur était 360. Le client a repris de lui-même après le refus de son unique show_hint pour curseur obsolète. Aucune bulle affichée dans cet essai desktop. Le test confirme la continuité de lecture dans ces conditions, sans valider le coaching en appel réel ni une simple commande de démarrage sans consigne de suivi.

Le mode conversation standard de ChatGPT reste à tester. Le verrouillage du Mac a empêché le lancement de l’essai Claude Desktop. Les deux configurations temporaires ont été retirées. Le bundle installé n’a pas été remplacé.

Le 17 décembre, un test MCP sur le bundle signé a reproduit le retard de la première bulle. Le serveur a renvoyé le segment manquant et le curseur actualisé sans afficher le conseil périmé. Après réévaluation simulée et nouvel appel, AppKit a confirmé la visibilité du panneau. La boucle d’une heure n’a pas été rejouée avec ce correctif. Claude Desktop a été rouvert, sans démarrer la réunion de test.

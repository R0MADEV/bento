# Qué se expone fuera de la app, y qué no

El daemon sirve dos caminos que no son la app de escritorio: el socket IPC
(local, para el CLI y el TUI) y el servidor HTTP del móvil (LAN o Tailscale,
protegido por un token). Todo lo que se añade ahí amplía la superficie, así
que la regla es explícita.

## Se expone

| qué | por qué |
|---|---|
| Terminales | Es el caso de uso original: seguir un agente desde el móvil. |
| Review (diff, PRs, comentarios, correr la review) | Revisar es leer y comentar; el agente corre en modo solo lectura y sobre un worktree aislado. |
| Proyectos abiertos | Solo rutas y rama, para elegir sobre qué proyecto trabajar. |
| Tareas (worktrees), **solo lectura** | Responder "¿en qué anda cada rama?" desde fuera. Por HTTP va la lista con sus insignias, los ficheros sin commitear de una tarea y el diff de cada uno (`/api/tasks/changes`, `/api/tasks/changes/file`), solo de tareas de los proyectos compartidos con la app: una ruta que llega por la red no hace correr `git` en cualquier carpeta. Por el socket IPC va además el estado y el historial (`tasks.status`, `tasks.log`, `tasks.upstream`, `tasks.fixup`), que el CLI usa. |
| Jira: tableros e incidencias, **moverlas y comentarlas** | Seguir y empujar el trabajo desde el móvil. Usa las cuentas guardadas en el Mac, que nunca salen de él (la lista de cuentas no lleva ni email ni token). Las dos escrituras son pequeñas y se deshacen en Jira: una transición se vuelve a mover y un comentario se borra. Crear incidencias o editar su descripción se queda en el escritorio. El móvil no repite una escritura que perdió la conexión: podría haberse hecho ya. |
| Agentes de una tarea: sus sesiones y **retomar una** | Seguir con un agente desde el móvil donde se dejó. Solo de tareas de los proyectos compartidos (`/api/agents/sessions`, `/api/agents/resume`). La lista lleva agente, id y fecha, no la conversación. Retomar abre una terminal de la tarea con el comando que arma `bento_sessions` (agente conocido, id plano, sesión guardada en disco): nada de lo que llega por la red se ejecuta tal cual. No da más que lo que ya da abrir una terminal en la tarea. |
| Docker: listar contenedores, **solo lectura** | Saber qué se ha caído es la mitad de la razón para mirar el móvil. |

## No se expone, y no por ahora

| qué | por qué |
|---|---|
| **Vault** | Son secretos cifrados con la contraseña maestra. Exponerlos por HTTP cambia el modelo de amenaza entero: pasa de "quien tenga tu portátil desbloqueado" a "quien tenga el token". |
| **Bases de datos** | Las credenciales viven en el Vault y las consultas escriben. Un cliente SQL detrás de un token en la LAN es una puerta trasera al dato de producción. La lógica vive en `bento-db` (reutilizable), pero no se enchufa ni al socket IPC ni al HTTP. Construir el SQL también vive ahí (`bento_db::query`): entrecomillar un nombre o escapar un literal no puede estar escrito dos veces, una por lenguaje. |
| **Escrituras de tareas** (crear, borrar, commitear, rebasear, restaurar) | Son destructivas. Van por el socket IPC, que es local — el CLI las usa —, pero no por HTTP: un token en la LAN no es una confirmación. |
| **Ajustes y credenciales de Jira** (cuentas, emails, tokens) | Mismo motivo que el Vault. Las incidencias sí van (arriba); quién las pide, no. |
| **Arrancar, parar o reiniciar contenedores** | Va por el socket IPC (el CLI lo usa), no por HTTP: parar la base de datos de producción desde el móvil no debería estar a un token de distancia. |
| **Preparar devcontainers** (aislar el compose, aplicar recetas) | Reescribe ficheros del worktree. Va por el socket IPC (el CLI lo usa), no por HTTP. |
| **Notas y memorias** | Son apuntes del usuario sobre su trabajo. Se leen y escriben por el socket IPC, que es local; por HTTP no, porque un token en la LAN no es la misma confianza que tu portátil desbloqueado. |

## Antes de exponer algo nuevo

1. ¿Es lectura? Si escribe, ¿qué se rompe si alguien lo llama dos veces, o con
   los parámetros cambiados?
2. ¿Valida sus entradas en el propio handler compartido, y no solo en el
   transporte? (`is_safe_branch`, `is_safe_relative_path`.)
3. ¿Puede alguien con el token llegar a un secreto, directa o indirectamente?

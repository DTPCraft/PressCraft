# Subir PressCraft a GitHub con GitHub Desktop

Estas instrucciones publican PressCraft en tu cuenta de GitHub usando la app **GitHub Desktop**
(ya está instalada en este Mac). GitHub Desktop solo está en inglés, así que los botones aparecen
aquí con su nombre en inglés y su traducción.

## Antes de empezar

**Qué se sube.** Solo la carpeta `app` (dentro de *Documentos ▸ Craft Anything ▸ PressCraft*): el
código, los iconos, el README, la hoja de ruta y el flujo que compila PressCraft para cada sistema.
Son unos 300 archivos y menos de 3 MB.

**Qué no se sube.** El archivo `.gitignore` de la carpeta deja fuera:

- `target`: las compilaciones, de varios gigas.
- `shots`: las capturas de las pruebas.
- `research`: las capturas de Pixelmator Pro, Affinity y otras apps, que no son tuyas.
- Los archivos `.DS_Store` del Finder.

Tampoco se sube nada de fuera de `app`, como los registros de Craft Anything.

**Elige una licencia (recomendable).** Sin licencia, el código se puede ver, pero nadie tiene
permiso para usarlo ni modificarlo. Las más habituales son:

- **MIT**: cualquiera puede usarlo, también en apps comerciales, si mantiene tu nombre.
- **Apache 2.0**: como MIT, y además protege frente a reclamaciones de patentes.
- **GPL 3.0**: quien distribuya una versión modificada debe publicar su código con la misma licencia.

Puedes elegirla en el paso 4 o añadirla más tarde desde la web de GitHub (lo explica el apartado
«Añadir la licencia más tarde»).

## 1. Iniciar sesión

1. Abre **GitHub Desktop**.
2. Menú **GitHub Desktop ▸ Settings…** (Ajustes) ▸ **Accounts** ▸ **Sign in**, y entra con tu
   cuenta de GitHub. Si no tienes una, créala gratis en github.com.

## 2. Mantener tu correo en privado (recomendado)

Cada cambio que publicas lleva un nombre y un correo. Para no mostrar tu correo personal:

1. En **github.com ▸ Settings ▸ Emails**, activa **Keep my email addresses private**.
2. En **GitHub Desktop ▸ Settings… ▸ Git**, elige en *Email* la dirección que termina en
   `@users.noreply.github.com`.

## 3. Convertir la carpeta `app` en un repositorio

1. Menú **File ▸ Add Local Repository…** (Añadir repositorio local).
2. Pulsa **Choose…** y elige la carpeta **app** (*Documentos ▸ Craft Anything ▸ PressCraft ▸ app*).
3. Aparecerá *«This directory does not appear to be a Git repository»* (esta carpeta aún no es un
   repositorio). Es lo normal: pulsa el enlace **create a repository** (crear un repositorio).

## 4. Crear el repositorio

En el cuadro **Create a New Repository**:

| Campo | Qué poner |
| --- | --- |
| **Name** | Déjalo como está («app»). El nombre que verá todo el mundo se pone en el paso 6. Si lo cambias aquí, se crearía otra carpeta vacía. |
| **Description** | `Ilustración, maquetación y fotografía en una sola app (Draw, Form y Pixel)` |
| **Local Path** | Déjalo como está (la carpeta *PressCraft*). |
| **Initialize this repository with a README** | Desmarcado: ya hay uno. |
| **Git Ignore** | **None** (ninguno): ya hay uno. |
| **License** | La que hayas elegido, o **None** para decidirlo después. |

Pulsa **Create Repository**. GitHub Desktop guarda un primer cambio, «Initial commit», con todos los
archivos.

## 5. Comprobar qué se va a subir

Abre la pestaña **History** (historial) y pulsa **Initial commit**. En la lista deben aparecer
`.github/workflows/build.yml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `ROADMAP.md`, `build.rs` y
las carpetas `assets`, `mobile`, `packaging` (los instaladores) y `src`.

En esa lista **no deben aparecer** `target`, `shots` ni `research`. Si aparecen, no publiques todavía:
el archivo `.gitignore` no está en la carpeta. En el Finder, pulsa ⇧⌘. para ver los archivos ocultos
y comprueba que está dentro de `app`.

## 6. Publicar en GitHub

1. Pulsa **Publish repository** (publicar repositorio), en la barra de arriba.
2. En **Name**, cambia «app» por **PressCraft**.
3. **Description**: la misma del paso 4.
4. **Keep this code private** (mantener el código privado):
   - marcado: solo tú (y quien invites) lo ve;
   - desmarcado: el repositorio es público.

   Lee antes la nota sobre los minutos de compilación, más abajo.
5. **Organization**: **None**, salvo que quieras publicarlo en una organización tuya.
6. Pulsa **Publish Repository**.

Al terminar, **Repository ▸ View on GitHub** abre la página del repositorio en el navegador.

## 7. Las compilaciones automáticas

Cada vez que publicas cambios, GitHub compila PressCraft solo, con el flujo «Compilar», y crea
**un instalador universal por sistema**: cada uno lleva las dos versiones de su sistema e instala
la del procesador del equipo.

| Trabajo | Instalador | Para |
| --- | --- | --- |
| macOS (Apple Silicon e Intel) · .dmg | `PressCraft-<versión>-macOS.dmg` | todos los Mac con macOS 10.15 o posterior |
| Windows (x64 y ARM64) · instalador | `PressCraft-<versión>-Windows-Setup.exe` | PC con Windows 10 u 11 de 64 bits, Intel, AMD o ARM |
| Linux (x64 y ARM64) · .deb | `presscraft_<versión>_all.deb` | Debian, Ubuntu y derivados, en PC o en ARM |
| Android (ARM64 y x64) · .apk | `PressCraft-<versión>-Android.apk` | teléfonos, tabletas, Chromebooks y emuladores |
| iPhone y iPad · .ipa | `PressCraft-<versión>-iOS.ipa` | iPhone y iPad con iOS o iPadOS 15 o posterior |

Cada trabajo también **prueba su instalador**: lo instala, comprueba que eligió el programa del
procesador del equipo, que PressCraft arranca y, en Windows y Linux, que se desinstala sin dejar
nada. El .deb se prueba además en un equipo ARM64 emulado. El .ipa se abre y se revisa por dentro
(programa para iPhone y iPad, versión, iconos y firma).

1. En la página del repositorio, abre la pestaña **Actions**.
2. Pulsa la ejecución más reciente de **Compilar**. La primera tarda entre 20 y 40 minutos; las
   siguientes, menos, porque GitHub guarda lo ya compilado.
3. Al acabar, el apartado **Artifacts** del final tiene un archivo por sistema: **PressCraft-macOS**,
   **PressCraft-Windows**, **PressCraft-Linux**, **PressCraft-iOS** y **PressCraft-Android**. Cada
   uno es un .zip con el instalador dentro.
4. Para compilar sin publicar nada nuevo: **Actions ▸ Compilar ▸ Run workflow**.

Si algún sistema sale en rojo, copia el mensaje de error y pídeme que lo arregle. Cómo se abre
cada instalador la primera vez (los avisos de macOS y de Windows): README.md, apartado
«Instaladores».

**Si el repositorio es privado:**

- GitHub da 2.000 minutos de compilación gratis al mes.
- Los minutos en Mac cuentan diez veces, y cada envío compila dos veces en Mac (macOS e iPhone/iPad).
- Con pocos envíos se pueden agotar. Si envías otro cambio mientras compila, la compilación anterior
  se cancela sola para no gastar minutos.
- En un repositorio **público**, las compilaciones son gratuitas.

## 8. Publicar los cambios siguientes

Cuando PressCraft cambie (por ejemplo, después de una nueva ronda en Craft Anything):

1. Abre GitHub Desktop: en **Changes** (cambios) verás los archivos modificados.
2. Abajo a la izquierda, escribe un resumen corto del cambio, por ejemplo `Barra de herramientas a
   la izquierda`.
3. Pulsa **Commit to main** (guardar el cambio).
4. Pulsa **Push origin** (enviarlo a GitHub). Se compila de nuevo solo.

La carpeta oculta `.git` que crea GitHub Desktop dentro de `app` no afecta ni a Craft Anything ni a
la compilación.

## 9. Publicar una versión con los instaladores

Los **Artifacts** solo se pueden descargar con tu cuenta y caducan a los 90 días. Para dejar los
instaladores en la página del repositorio (**Releases**), con su número de versión:

1. Cambia la versión en `Cargo.toml` (la línea `version = "0.2.0"`, por ejemplo a `0.3.0`) y
   publícalo: **Commit to main ▸ Push origin**.
2. En GitHub Desktop, abre la pestaña **History** (historial), haz clic derecho en ese cambio y elige
   **Create Tag…**. Escribe la versión con una `v` delante, por ejemplo `v0.3.0`, y pulsa
   **Create Tag**.
3. Pulsa **Push origin**: envía la etiqueta.

GitHub compila todo y, si todo sale bien, crea la versión **PressCraft 0.3.0** en **Releases** con
los cinco instaladores (también el .ipa de iPhone y iPad). En un repositorio privado solo la ven
las personas con acceso a él.

## El paquete de Android y su firma

La compilación de Android produce un solo archivo, **PressCraft-<versión>-Android.apk**, que sirve
para teléfonos y tabletas (ARM64) y para emuladores y Chromebooks (x64). Android solo instala
paquetes firmados.

**Sin hacer nada:** cada compilación crea una clave de prueba. El paquete se instala para probarlo,
pero cada versión lleva una clave distinta. Para actualizar, desinstala la anterior.

**Para publicarlo en Google Play** necesitas una clave permanente. Créala una vez y guárdala en los
secretos del repositorio:

1. En la página del repositorio, abre **Settings ▸ Secrets and variables ▸ Actions ▸ New repository
   secret**.
2. Crea `ANDROID_KEYSTORE_BASE64` con el archivo de la clave convertido a texto. En Terminal:
   `base64 -i mi-clave.keystore | pbcopy` lo copia; después pégalo.
3. Crea `ANDROID_KEYSTORE_PASSWORD` con su contraseña.

Desde entonces, la compilación usa esa clave. Guarda una copia de la clave fuera del ordenador: sin
ella no podrás publicar actualizaciones en Google Play.

## Añadir la licencia más tarde

En la página del repositorio:

1. Pulsa **Add file ▸ Create new file**.
2. Escribe `LICENSE` como nombre. Aparecerá **Choose a license template**: elige la licencia.
3. Pulsa **Review and submit ▸ Commit changes**.
4. Después, en GitHub Desktop, pulsa **Fetch origin ▸ Pull origin** para traer ese archivo a tu Mac.

## Problemas frecuentes

- **«A repository with this name already exists»**: ya tienes un repositorio llamado PressCraft
  en GitHub. Elige otro nombre o borra el antiguo en su página (**Settings ▸ Delete this repository**).
- **«Authentication failed»** al publicar: cierra sesión y vuelve a entrar en **Settings… ▸
  Accounts**.
- **Archivos de más de 100 MB**: GitHub los rechaza. PressCraft no tiene ninguno; si aparece alguno,
  probablemente se coló algo de `target`. Revisa el paso 5.
- **Android: «Did not expect a `[workspace]`»**: ocurría en la primera versión publicada y ya está
  corregido. Envía los cambios (**Commit to main ▸ Push origin**) y se compilará de nuevo.
- **«The configuration 'macos-14-…' is not supported»**: GitHub retira las versiones antiguas de
  macOS. Las compilaciones para Mac, iPhone y iPad ya piden la versión vigente (`macos-latest`).
  Envía los cambios y se compilará de nuevo.
- **Linux ARM64 «Waiting for a runner»**: ocurría porque los equipos ARM de GitHub no siempre están
  disponibles en repositorios privados. Ahora las dos versiones de Linux se compilan en el mismo
  equipo y la de ARM64 se prueba en un equipo emulado, así que no hay que esperar a ninguno.
- **«Publicar la versión» falla con «already exists»**: ya hay una versión con esa etiqueta. Usa un
  número nuevo (paso 9).

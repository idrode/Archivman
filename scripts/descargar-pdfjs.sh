#!/bin/sh
# Descarga PDF.js precompilado (versión fija, sha256 comprobado) y lo deja
# recortado en web/vendor/pdfjs. Se ejecuta a mano solo para cambiar de versión;
# el resultado se guarda en git para no depender de internet ni de npm.
set -eu

VERSION=6.5.438
SHA256=fcbe9ba21d9911843e3502adc178a7f549a524a4055f887bedc942e5490c6ba1
IDIOMAS="es-ES fr en-US"
URL="https://github.com/mozilla/pdf.js/releases/download/v$VERSION/pdfjs-$VERSION-dist.zip"

RAIZ=$(cd "$(dirname "$0")/.." && pwd)
DESTINO="$RAIZ/web/vendor/pdfjs"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

curl -fsSL -o "$TMP/pdfjs.zip" "$URL"
echo "$SHA256  $TMP/pdfjs.zip" | sha256sum -c -
mkdir "$TMP/zip"
unzip -q "$TMP/pdfjs.zip" -d "$TMP/zip"

cd "$TMP/zip"
find . -name '*.map' -delete
rm -f web/compressed.tracemonkey-pldi-09.pdf web/debugger.css web/debugger.mjs
for d in web/locale/*/; do
    nombre=$(basename "$d")
    case " $IDIOMAS " in *" $nombre "*) ;; *) rm -rf "$d" ;; esac
done
# locale.json solo con los idiomas que quedan
printf '{' > web/locale/locale.json
primero=1
for i in $IDIOMAS; do
    clave=$(echo "$i" | tr 'A-Z' 'a-z')
    [ $primero = 1 ] || printf ',' >> web/locale/locale.json
    printf '"%s":"%s/viewer.ftl"' "$clave" "$i" >> web/locale/locale.json
    primero=0
done
printf '}\n' >> web/locale/locale.json
echo "$VERSION" > VERSION

rm -rf "$DESTINO"
mkdir -p "$DESTINO"
cp -r . "$DESTINO"
echo "PDF.js $VERSION en $DESTINO ($(du -sh "$DESTINO" | cut -f1))"

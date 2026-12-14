<p align="center">
  <img src="assets/icon.png" alt="Icono de PhotoPress" width="128" />
</p>

<h1 align="center">PhotoPress</h1>

<p align="center">
  <strong>Comprime y marca de agua lotes de fotos JPEG en tu escritorio, de forma rápida, privada y sin subir nada a internet.</strong>
</p>

<p align="center">
  <strong>100 % gratis y de código abierto</strong> · Sin cuentas, sin anuncios y sin límites ocultos.
</p>

## ¿Qué es PhotoPress?

PhotoPress es una aplicación de escritorio nativa, ligera y multiplataforma, **gratis y open source**, para preparar fotografías JPEG antes de publicarlas o compartirlas. Permite combinar dos etapas en una sola pasada —**compresión/redimensionado** y **marca de agua**— con previsualización en tiempo real, procesamiento por lotes en paralelo y control total sobre la carpeta de salida y los metadatos.

Todo el procesamiento ocurre localmente: tus fotos nunca salen de tu equipo.

## Características principales

### 📦 Compresión y redimensionado

- Ajusta la **calidad JPEG** con vista del tamaño estimado por archivo.
- Limita el **lado más largo** de las imágenes (nunca amplía imágenes pequeñas).
- Redimensionado de alta calidad con filtro Lanczos.
- La compresión se aplica antes de la marca de agua, por lo que los tamaños en píxeles de la marca se refieren a la imagen final.

### 🖋️ Marca de agua

- Imágenes de marca en formato **PNG, JPG/JPEG, WebP y BMP**.
- **Biblioteca de marcas de agua**: guarda tus logos o firmas habituales y reutilízalos con un clic.
- Opción de convertir **fondo blanco en transparente** (ideal para logos JPG).
- **Posición**: esquinas, bordes centrados, centro o **mosaico (tiled)**.
- **Tamaño** relativo al ancho de la foto (porcentaje) o en píxeles fijos.
- Control de **opacidad** y márgenes proporcionales automáticos.
- Si solo se activa la marca de agua, el JPEG se guarda con la máxima calidad.

### 👁️ Previsualización

- Vista previa del resultado en tiempo real mientras cambias los ajustes.
- Navegación entre las fotos de la carpeta con tira de miniaturas.
- Estimación del peso final y del ahorro total antes de exportar.

### 📁 Salida configurable

- **Subcarpeta de salida** personalizable (siempre dentro de la carpeta de origen).
- Procesa **subcarpetas de forma recursiva** manteniendo la estructura de directorios.
- Nombres de archivo: **igual**, sufijo `_wm` o prefijo `wm_`.
- Gestión de **metadatos**: conservar EXIF e ICC (aplicando y limpiando la orientación), aplicar solo la orientación o ignorar EXIF por completo.
- Opción de **sobrescribir** o saltar archivos existentes.
- Ignora automáticamente archivos ocultos y recursos de macOS (`._*`), y nunca vuelve a procesar la carpeta de salida.

### ⚡ Rendimiento y control

- Procesamiento **en paralelo** aprovechando todos los núcleos del procesador.
- Barra de progreso, archivo actual y posibilidad de **cancelar** en cualquier momento.
- Informe final con archivos procesados, omitidos, errores detallados, tiempo transcurrido y reducción de tamaño.
- Los errores por archivo se notifican sin detener el resto del lote.

### 🖥️ Integración con el escritorio

- Añade **«Abrir con PhotoPress»** al menú contextual de las carpetas:
  - **macOS**: crea y registra `PhotoPress.app` en `~/Applications`.
  - **Windows**: entrada en el registro para carpetas.
  - **Linux**: script de Nautilus, servicio de KDE y entrada `.desktop`.
- Abre una carpeta directamente desde la línea de comandos.
- Recuerda automáticamente la última carpeta, las opciones, la marca de agua seleccionada y el tamaño de la ventana.

## Formatos admitidos

| Tipo | Formatos |
| --- | --- |
| Entrada (fotos) | JPG, JPEG |
| Marca de agua | PNG, JPG, JPEG, WebP, BMP |
| Salida | JPEG |

## Requisitos

- [Rust](https://www.rust-lang.org/) estable (el proyecto usa *edition 2024*).
- En **Linux**, las bibliotecas necesarias para compilar interfaces gráficas:

```bash
sudo apt-get install -y \
  libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev pkg-config
```

## Instalación y compilación

Clona el repositorio y compila en modo release:

```bash
git clone https://github.com/gerusadevops/PixelManager.git
cd PixelManager
cargo build --release --locked
```

El ejecutable quedará en `target/release/PhotoPress` (`PhotoPress.exe` en Windows).

También puedes ejecutarlo directamente en desarrollo:

```bash
cargo run --release
```

La integración continua compila automáticamente para **macOS, Windows y Linux** en cada cambio y publica los binarios como artefactos de GitHub Actions.

## Uso

1. **Elige una carpeta** con fotos JPEG o ábrela desde la línea de comandos:

   ```bash
   PhotoPress /ruta/a/mis/fotos
   ```

2. Activa **Compresión** y/o **Marca de agua** y ajusta las opciones a tu gusto.
3. Revisa el resultado y el tamaño estimado en la **previsualización**.
4. Configura la carpeta de salida, el nombre de archivo y el tratamiento de metadatos.
5. Pulsa **Export Now**. Puedes seguir el progreso y cancelar en cualquier momento; al terminar verás un resumen con el resultado y los posibles errores.

### Integración con el menú contextual de carpetas

```bash
# Añadir "Abrir con PhotoPress" al menú contextual de carpetas
PhotoPress --install-context-menu

# Quitarlo de nuevo
PhotoPress --uninstall-context-menu
```

## Estructura del proyecto

```text
├── src/
│   ├── main.rs              # Punto de entrada, CLI e integración con el SO
│   ├── ui/app.rs            # Interfaz gráfica (egui/eframe)
│   └── core/
│       ├── encode.rs        # Codificación JPEG y metadatos EXIF/ICC
│       ├── integration.rs   # Menú contextual por sistema operativo
│       ├── library.rs       # Biblioteca de marcas de agua
│       ├── options.rs       # Opciones de procesamiento y validación
│       ├── process.rs       # Procesamiento por lotes en paralelo
│       ├── scan.rs          # Descubrimiento de fotos y rutas de salida
│       ├── settings.rs      # Persistencia de preferencias
│       ├── thumbs.rs        # Miniaturas
│       └── watermark.rs     # Composición de marcas de agua
├── assets/                  # Icono y fuentes (JetBrains Mono, iconos Lucide)
└── .github/workflows/       # Compilación y pruebas multiplataforma
```

## Desarrollo

```bash
# Ejecutar las pruebas
cargo test --locked

# Compilar en modo release
cargo build --release --locked
```

La configuración del usuario se guarda en el directorio de configuración del sistema operativo, bajo `PhotoPress` (`settings.json`), y las marcas de agua de la biblioteca en el directorio de datos de la aplicación.

## Tecnología

Construido en **Rust** sobre [egui/eframe](https://github.com/emilk/egui), con [image](https://github.com/image-rs/image) para decodificación y codificación, [Rayon](https://github.com/rayon-rs/rayon) para procesamiento paralelo, [rfd](https://github.com/PolyMeilex/rfd) para los diálogos nativos e [img-parts](https://github.com/forensicmatt/img-parts) para el manejo de metadatos JPEG.

Las fuentes y los iconos incluidos en `assets/fonts` pertenecen a sus respectivos proyectos y conservan sus licencias originales (ver `assets/fonts/OFL.txt` y `assets/fonts/lucide-icons-LICENSE.txt`).

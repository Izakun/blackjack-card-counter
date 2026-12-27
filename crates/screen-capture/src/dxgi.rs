//! Capture par duplication d'écran DXGI (Windows 8 et plus) : l'image est copiée par la carte graphique, et
//! Windows ne fournit une nouvelle image que si l'écran a changé. Bien plus rapide que GDI.
//!
//! Limites, où l'appelant reprend la capture GDI : écrans tournés (l'image arrive dans le sens natif de l'écran),
//! session verrouillée ou changement de mode (accès perdu : la duplication est recréée à l'appel suivant).

use image::RgbImage;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter1, IDXGIFactory1,
    IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::Interface;

use crate::error::{CaptureError, Result};
use crate::region::Region;

fn fail(context: &str, e: &windows::core::Error) -> CaptureError {
    CaptureError::Backend(format!("DXGI, {context} : {e}"))
}

/// Duplication d'un écran, avec une copie de sa dernière image côté processeur.
struct Output {
    area: Region,
    duplication: IDXGIOutputDuplication,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    /// Une image a déjà été copiée dans `staging` (sinon, il faut attendre la première).
    has_frame: bool,
}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Output")
            .field("area", &self.area)
            .field("has_frame", &self.has_frame)
            .finish_non_exhaustive()
    }
}

/// Duplications des écrans non tournés, créées à la demande.
#[derive(Debug, Default)]
pub(crate) struct Duplicator {
    outputs: Vec<Output>,
    /// Les écrans ont été recensés (même s'il n'y en a aucun d'utilisable).
    ready: bool,
}

impl Duplicator {
    /// Capture `region`, qui doit tenir dans un seul écran non tourné ; `None` si DXGI ne peut pas la fournir
    /// (l'appelant passe alors par GDI).
    pub(crate) fn capture(&mut self, region: Region) -> Option<RgbImage> {
        if !self.ready {
            self.outputs = enumerate().unwrap_or_default();
            self.ready = true;
        }
        let index = self
            .outputs
            .iter()
            .position(|o| o.area.intersection(&region) == region)?;
        match self.outputs[index].grab(region) {
            Ok(img) => Some(img),
            Err(e) => {
                // Accès perdu (verrouillage, changement de mode…) : on recensera les écrans à l'appel suivant.
                log::debug!("{e}");
                self.outputs.clear();
                self.ready = false;
                None
            }
        }
    }
}

/// Recense les écrans branchés et non tournés, et crée leur duplication.
fn enumerate() -> Result<Vec<Output>> {
    // SAFETY: appels COM avec des pointeurs de sortie valides ; chaque objet est libéré par son `Drop`.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| fail("fabrique", &e))?;
        let mut outputs = Vec::new();
        let mut a = 0;
        while let Ok(adapter) = factory.EnumAdapters1(a) {
            a += 1;
            let mut o = 0;
            while let Ok(output) = adapter.EnumOutputs(o) {
                o += 1;
                let Ok(desc) = output.GetDesc() else { continue };
                let unrotated = desc.Rotation == DXGI_MODE_ROTATION_IDENTITY
                    || desc.Rotation == DXGI_MODE_ROTATION_UNSPECIFIED;
                if !desc.AttachedToDesktop.as_bool() || !unrotated {
                    continue;
                }
                let r = desc.DesktopCoordinates;
                let area = Region::from_corners(r.left, r.top, r.right, r.bottom);
                match open(&adapter, &output, area) {
                    Ok(out) => outputs.push(out),
                    Err(e) => log::debug!("écran {area} sans duplication : {e}"),
                }
            }
        }
        Ok(outputs)
    }
}

/// Crée la duplication d'un écran et sa texture de copie.
unsafe fn open(
    adapter: &IDXGIAdapter1,
    output: &windows::Win32::Graphics::Dxgi::IDXGIOutput,
    area: Region,
) -> Result<Output> {
    // SAFETY: voir `enumerate` ; les descripteurs sont entièrement remplis avant usage.
    unsafe {
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )
        .map_err(|e| fail("périphérique", &e))?;
        let device: ID3D11Device =
            device.ok_or_else(|| CaptureError::Backend("DXGI : pas de périphérique".into()))?;
        let context = context.ok_or_else(|| CaptureError::Backend("DXGI : pas de contexte".into()))?;
        let output1: IDXGIOutput1 = output.cast().map_err(|e| fail("écran", &e))?;
        let duplication = output1
            .DuplicateOutput(&device)
            .map_err(|e| fail("duplication", &e))?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: area.width,
            Height: area.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        device
            .CreateTexture2D(&raw const desc, None, Some(&raw mut staging))
            .map_err(|e| fail("texture", &e))?;
        let staging = staging.ok_or_else(|| CaptureError::Backend("DXGI : pas de texture".into()))?;
        Ok(Output {
            area,
            duplication,
            device,
            context,
            staging,
            has_frame: false,
        })
    }
}

/// Attente maximale d'une nouvelle image : au-delà, l'écran n'a pas changé et on reprend la précédente.
const WAIT_MS: u32 = 0;
/// Pour la toute première image, on attend un peu plus (Windows n'envoie rien tant que rien ne change).
const FIRST_WAIT_MS: u32 = 100;

impl Output {
    /// Image de `region` (coordonnées du bureau, dans cet écran).
    fn grab(&mut self, region: Region) -> Result<RgbImage> {
        self.refresh()?;
        if !self.has_frame {
            return Err(CaptureError::Backend("DXGI : aucune image reçue".into()));
        }
        // SAFETY: la texture de copie est lisible par le processeur ; `mapped` reste valide jusqu'à Unmap, et on
        // ne lit que des lignes et des colonnes dans les limites de la texture.
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
                .map_err(|e| fail("lecture", &e))?;
            let (x0, y0) = (
                (region.x - self.area.x) as usize,
                (region.y - self.area.y) as usize,
            );
            let (w, h) = (region.width as usize, region.height as usize);
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData.cast::<u8>();
            let mut rgb = Vec::with_capacity(w * h * 3);
            for y in 0..h {
                let row = std::slice::from_raw_parts(base.add((y0 + y) * pitch + x0 * 4), w * 4);
                for px in row.as_chunks::<4>().0 {
                    rgb.extend_from_slice(&[px[2], px[1], px[0]]);
                }
            }
            self.context.Unmap(&self.staging, 0);
            RgbImage::from_raw(region.width, region.height, rgb)
                .ok_or_else(|| CaptureError::Backend("DXGI : image incomplète".into()))
        }
    }

    /// Copie la nouvelle image de l'écran s'il y en a une.
    fn refresh(&mut self) -> Result<()> {
        let wait = if self.has_frame { WAIT_MS } else { FIRST_WAIT_MS };
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: pointeurs de sortie valides ; chaque image acquise est rendue par ReleaseFrame.
        unsafe {
            match self
                .duplication
                .AcquireNextFrame(wait, &raw mut info, &raw mut resource)
            {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(()),
                Err(e) => return Err(fail("image suivante", &e)),
            }
            let copied = resource
                .ok_or_else(|| CaptureError::Backend("DXGI : image vide".into()))
                .and_then(|r| {
                    r.cast::<ID3D11Texture2D>()
                        .map_err(|e| fail("texture de l'écran", &e))
                })
                .map(|texture| {
                    self.context.CopyResource(&self.staging, &texture);
                });
            let released = self
                .duplication
                .ReleaseFrame()
                .map_err(|e| fail("rendu de l'image", &e));
            copied?;
            released?;
            // Une image sans contenu nouveau (seul le curseur a bougé) a quand même été copiée : sans effet.
            let _ = &self.device;
            self.has_frame = true;
        }
        Ok(())
    }
}

//! Exécution des modèles : un trait [`Model`] (pour pouvoir tester les étages avec de faux modèles) et son
//! implémentation par onnxruntime, chargé dynamiquement depuis `onnxruntime.dll` / `libonnxruntime.so`.

use std::path::Path;

use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;

use crate::error::{Error, Result};

/// Tenseur d'entrée à 4 dimensions (NCHW), valeurs contiguës.
#[derive(Debug, Clone, PartialEq)]
pub struct Tensor4 {
    /// Dimensions : nombre, canaux, hauteur, largeur.
    pub shape: [usize; 4],
    /// Valeurs, dans l'ordre de `shape`.
    pub data: Vec<f32>,
}

impl Tensor4 {
    /// Tenseur rempli de zéros.
    #[must_use]
    pub fn zeros(shape: [usize; 4]) -> Self {
        Self {
            shape,
            data: vec![0.0; shape.iter().product()],
        }
    }
}

/// Une sortie de modèle : dimensions et valeurs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// Dimensions.
    pub shape: Vec<usize>,
    /// Valeurs, dans l'ordre de `shape`.
    pub data: Vec<f32>,
}

/// Un modèle : une entrée, des sorties dans un ordre fixe.
pub trait Model: Send {
    /// Lance le modèle.
    ///
    /// # Errors
    /// Si le moteur d'inférence échoue (entrée de mauvaise forme, mémoire…).
    fn run(&mut self, input: &Tensor4) -> Result<Vec<Output>>;
}

/// Où calculer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Accelerator {
    /// Processeur.
    #[default]
    Cpu,
    /// Carte graphique, par `DirectML` (Windows ; il faut la version `DirectML` d'onnxruntime). Si elle n'est pas
    /// disponible, le calcul reste sur le processeur.
    Gpu,
}

/// Réglages des sessions onnxruntime.
#[derive(Debug, Clone, Copy)]
pub struct SessionOptions {
    /// Threads de calcul par session (processeur).
    pub threads: usize,
    /// Où calculer.
    pub accelerator: Accelerator,
}

impl Default for SessionOptions {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
        Self {
            threads: (cores / 2).clamp(1, 8),
            accelerator: Accelerator::Cpu,
        }
    }
}

/// onnxruntime chargé en mémoire. À créer une seule fois par processus.
#[derive(Debug)]
pub struct Runtime {
    environment: ort::environment::Environment,
}

impl Runtime {
    /// Charge onnxruntime depuis le fichier `dylib` (`onnxruntime.dll` sous Windows).
    ///
    /// # Errors
    /// Si la bibliothèque est absente, d'une version incompatible, ou ne s'initialise pas.
    pub fn load(dylib: &Path) -> Result<Self> {
        if !dylib.is_file() {
            return Err(Error::RuntimeNotFound(dylib.to_path_buf()));
        }
        let environment = ort::init_from(dylib)
            .map_err(|e| Error::Runtime(e.to_string()))?
            .with_name("card-vision")
            .build()
            .map_err(|e| Error::Runtime(e.to_string()))?;
        Ok(Self { environment })
    }

    /// Ouvre un modèle ONNX depuis son contenu.
    ///
    /// # Errors
    /// Si le modèle est illisible.
    pub fn open(&self, model: &[u8], spec: ModelSpec, options: SessionOptions) -> Result<OnnxModel> {
        if options.accelerator == Accelerator::Gpu {
            match self.open_on(model, spec, options, Accelerator::Gpu) {
                Ok(model) => return Ok(model),
                Err(e) => log::warn!(
                    "carte graphique indisponible pour {} ({e}) : calcul sur le processeur",
                    spec.name
                ),
            }
        }
        self.open_on(model, spec, options, Accelerator::Cpu)
    }

    fn open_on(
        &self,
        model: &[u8],
        spec: ModelSpec,
        options: SessionOptions,
        on: Accelerator,
    ) -> Result<OnnxModel> {
        let mut builder = Session::builder(&self.environment)
            .and_then(|b| {
                b.with_optimization_level(GraphOptimizationLevel::Level3)
                    .map_err(Into::into)
            })
            .and_then(|b| b.with_intra_threads(options.threads).map_err(Into::into))
            // Par défaut, les threads d'onnxruntime tournent à vide entre deux calculs et occupent tout le
            // processeur.
            .and_then(|b| b.with_intra_op_spinning(false).map_err(Into::into));
        if on == Accelerator::Gpu {
            // DirectML ne prend en charge ni les motifs de mémoire ni l'exécution parallèle des nœuds.
            builder = builder
                .and_then(|b| b.with_memory_pattern(false).map_err(Into::into))
                .and_then(|b| b.with_parallel_execution(false).map_err(Into::into))
                .and_then(|b| {
                    b.with_execution_providers([ort::ep::DirectML::default()
                        .with_device_id(0)
                        .build()
                        .error_on_failure()])
                        .map_err(Into::into)
                });
        }
        let session = builder
            .and_then(|mut b| b.commit_from_memory(model))
            .map_err(|e| Error::Model {
                name: spec.name,
                reason: e.to_string(),
            })?;
        Ok(OnnxModel {
            session,
            spec,
            accelerator: on,
        })
    }
}

/// Noms de l'entrée et des sorties d'un modèle.
#[derive(Debug, Clone, Copy)]
pub struct ModelSpec {
    /// Nom pour les messages.
    pub name: &'static str,
    /// Nom de l'entrée.
    pub input: &'static str,
    /// Noms des sorties, dans l'ordre où [`Model::run`] les rend.
    pub outputs: &'static [&'static str],
}

/// Un modèle exécuté par onnxruntime.
#[derive(Debug)]
pub struct OnnxModel {
    session: Session,
    spec: ModelSpec,
    accelerator: Accelerator,
}

impl OnnxModel {
    /// Où ce modèle calcule réellement (la carte graphique demandée peut avoir été refusée).
    #[must_use]
    pub fn accelerator(&self) -> Accelerator {
        self.accelerator
    }
}

impl Model for OnnxModel {
    fn run(&mut self, input: &Tensor4) -> Result<Vec<Output>> {
        let name = self.spec.name;
        let fail = |e: ort::Error| Error::Inference {
            name,
            reason: e.to_string(),
        };
        let tensor = TensorRef::from_array_view((input.shape, input.data.as_slice())).map_err(fail)?;
        let outputs = self
            .session
            .run(ort::inputs![self.spec.input => tensor])
            .map_err(fail)?;
        self.spec
            .outputs
            .iter()
            .map(|&output| {
                let value = outputs.get(output).ok_or_else(|| Error::Inference {
                    name,
                    reason: format!("sortie « {output} » absente"),
                })?;
                let (shape, data) = value.try_extract_tensor::<f32>().map_err(fail)?;
                Ok(Output {
                    shape: shape.iter().map(|&d| d.max(0) as usize).collect(),
                    data: data.to_vec(),
                })
            })
            .collect()
    }
}

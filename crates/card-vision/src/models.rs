//! Modèles intégrés au binaire.

/// Détecteur de coins (`cards.onnx`) : repère les index de cartes, avec un premier avis sur leur nom.
pub const FINDER: &[u8] = include_bytes!("../models/cards.onnx");
/// Lecteur de coins (`corners.onnx`) : nomme un coin agrandi, ou dit que ce n'en est pas un.
pub const READER: &[u8] = include_bytes!("../models/corners.onnx");

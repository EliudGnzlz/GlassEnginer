//! Filtros de audio por fuente, mecanismo de Unity (.150): los
//! componentes `AudioLowPassFilter`, `AudioHighPassFilter`,
//! `AudioDistortionFilter`, `AudioReverbFilter` y `AudioEchoFilter`
//! viven en el mismo GameObject que el `AudioSource` y procesan su
//! señal de verdad. Antes eran respaldo local «sin aplicar».
//!
//! Rangos y defectos de la documentación de Unity: cutoff
//! 10..=22000 Hz (defecto 5000), resonancia Q 1..=10 (defecto 1),
//! distortionLevel 0..=1 (defecto 0.5), echo delay 10..=5000 ms
//! (defecto 500) y decayRatio 0..=1 (defecto 0.5). Todo valor que
//! cruza el FFI se acota aquí, en el borde, venga de donde venga.

/// Cadena de filtros de una fuente. `None` = ese filtro no está en
/// el GameObject (o está desactivado: en Unity un Behaviour
/// desactivado no procesa).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FiltrosFuente {
    /// (cutoff Hz, resonancia Q)
    pub low_pass: Option<(f32, f32)>,
    /// (cutoff Hz, resonancia Q)
    pub high_pass: Option<(f32, f32)>,
    /// distortionLevel 0..=1
    pub distortion: Option<f32>,
    pub reverb: Option<ReverbParams>,
    pub echo: Option<EchoParams>,
}

/// Parámetros de `AudioReverbFilter` que alimentan el DSP. Unity
/// usa un modelo tipo EAX con muchos mandos; aquí se mapean los que
/// tienen equivalente real en el reverb de kira (feedback, damping,
/// mix) y el resto sigue guardado en el componente C#.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbParams {
    /// decayTime en segundos (defecto Unity 1.49).
    pub decay_time: f32,
    /// room en mB (defecto -1000).
    pub room: f32,
    /// reverbLevel en mB (defecto 200).
    pub reverb_level: f32,
    /// decayHFRatio (defecto 0.83).
    pub decay_hf_ratio: f32,
}

/// Parámetros de `AudioEchoFilter` (Unity): delay 10..=5000 ms
/// (defecto 500), decayRatio 0..=1 (defecto 0.5), dryMix y wetMix
/// 0..=1 (defecto 1 y 1, suma aditiva en Unity).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EchoParams {
    pub delay_ms: f32,
    pub decay_ratio: f32,
    pub dry_mix: f32,
    pub wet_mix: f32,
}

impl Default for EchoParams {
    fn default() -> Self {
        Self { delay_ms: 500.0, decay_ratio: 0.5, dry_mix: 1.0, wet_mix: 1.0 }
    }
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self {
            decay_time: 1.49,
            room: -1000.0,
            reverb_level: 200.0,
            decay_hf_ratio: 0.83,
        }
    }
}

fn acotar(v: f32, min: f32, max: f32, defecto: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        defecto
    }
}

impl FiltrosFuente {
    /// Acota cada parámetro a su rango de Unity. Un NaN/infinito que
    /// cruce el FFI cae al defecto de Unity, nunca al DSP.
    pub fn acotados(mut self) -> Self {
        if let Some((c, q)) = self.low_pass {
            self.low_pass = Some((acotar(c, 10.0, 22_000.0, 5_000.0), acotar(q, 1.0, 10.0, 1.0)));
        }
        if let Some((c, q)) = self.high_pass {
            self.high_pass = Some((acotar(c, 10.0, 22_000.0, 5_000.0), acotar(q, 1.0, 10.0, 1.0)));
        }
        if let Some(d) = self.distortion {
            self.distortion = Some(acotar(d, 0.0, 1.0, 0.5));
        }
        if let Some(r) = self.reverb {
            self.reverb = Some(ReverbParams {
                decay_time: acotar(r.decay_time, 0.1, 20.0, 1.49),
                room: acotar(r.room, -10_000.0, 0.0, -1_000.0),
                reverb_level: acotar(r.reverb_level, -10_000.0, 2_000.0, 200.0),
                decay_hf_ratio: acotar(r.decay_hf_ratio, 0.1, 2.0, 0.83),
            });
        }
        if let Some(e) = self.echo {
            self.echo = Some(EchoParams {
                delay_ms: acotar(e.delay_ms, 10.0, 5_000.0, 500.0),
                decay_ratio: acotar(e.decay_ratio, 0.0, 1.0, 0.5),
                dry_mix: acotar(e.dry_mix, 0.0, 1.0, 1.0),
                wet_mix: acotar(e.wet_mix, 0.0, 1.0, 1.0),
            });
        }
        self
    }

    pub fn hay_alguno(&self) -> bool {
        self.low_pass.is_some()
            || self.high_pass.is_some()
            || self.distortion.is_some()
            || self.reverb.is_some()
            || self.echo.is_some()
    }
}

/// distortionLevel de Unity (0..=1) a drive/mix de kira: a 0 la
/// señal pasa limpia (mix seco), a 1 drive fuerte y todo wet.
pub fn distortion_a_kira(nivel: f32) -> (f64, f32) {
    let nivel = acotar(nivel, 0.0, 1.0, 0.5);
    // Drive en dB: 0 dB a nivel 0, +36 dB a nivel 1.
    (f64::from(nivel) * 36.0, nivel)
}

/// decayRatio de Unity (0..=1, fracción que sobrevive cada eco) a
/// feedback en dB de kira. decayRatio 0 = un solo eco sin
/// realimentación audible; 1 = casi sin pérdida (acotado a -0.5 dB
/// para no autooscilar).
pub fn echo_feedback_db(decay_ratio: f32) -> f64 {
    let d = acotar(decay_ratio, 0.0, 1.0, 0.5);
    if d <= 0.001 {
        -60.0
    } else {
        (20.0 * f64::from(d).log10()).clamp(-60.0, -0.5)
    }
}

/// dryMix/wetMix aditivos de Unity a mix de kira (crossfade de
/// potencia constante: salida = wet*sqrt(mix) + dry*sqrt(1-mix)).
/// mix = wet^2/(dry^2+wet^2) conserva la proporción seco/húmedo;
/// wet 0 = seco, dry 0 = solo eco, 1/1 = 0.5 (0.707 por lado).
pub fn echo_mix_kira(e: EchoParams) -> f32 {
    let e = FiltrosFuente { echo: Some(e), ..Default::default() }.acotados().echo.unwrap_or_default();
    let seco = e.dry_mix * e.dry_mix;
    let humedo = e.wet_mix * e.wet_mix;
    if seco + humedo <= f32::EPSILON { 0.0 } else { humedo / (seco + humedo) }
}

/// Eco con dryMix=0 y wetMix=0: en Unity es silencio total. El
/// mix de kira no puede silenciar (Mix(0) es seco), así que el
/// backend baja el volumen de la pista de la fuente.
pub fn echo_silencia(f: FiltrosFuente) -> bool {
    matches!(f.acotados().echo, Some(e) if e.dry_mix <= 0.0 && e.wet_mix <= 0.0)
}

/// Segundos de cola que una fuente parada debe seguir viva para no
/// cortar el eco/reverb al reciclarla (peces .150). Sin eco ni
/// reverb no hay cola; con ellos, el decay del reverb o unas
/// repeticiones del eco, acotado a 10 s.
pub fn cola_segundos(f: FiltrosFuente) -> f32 {
    let f = f.acotados();
    let mut cola = 0.0f32;
    if let Some(r) = f.reverb { cola = cola.max(r.decay_time); }
    if let Some(e) = f.echo {
        // Repeticiones hasta -60 dB según el feedback real: con
        // decayRatio alto la cola es larga (peces reauditoría).
        let perdida_db = -echo_feedback_db(e.decay_ratio);
        let repeticiones = if perdida_db > 0.0 { (60.0 / perdida_db).ceil() } else { 120.0 };
        cola = cola.max(e.delay_ms / 1000.0 * repeticiones as f32);
    }
    cola.min(10.0)
}

/// Parámetros Unity de reverb a (feedback, damping, mix) de kira.
/// - feedback: decayTime largo = sala que reverbera más; 1.49 s
///   (defecto) queda en ~0.72, 20 s cerca de 0.97, 0.1 s en 0.3.
/// - damping: decayHFRatio bajo = los agudos mueren antes = más
///   damping.
/// - mix: room y reverbLevel en mB; el defecto (-1000/200) da un
///   wet audible sin tapar el seco, y -10000 en ambos es seco.
pub fn reverb_a_kira(r: ReverbParams) -> (f64, f64, f32) {
    let r = FiltrosFuente {
        reverb: Some(r),
        ..Default::default()
    }
    .acotados()
    .reverb
    .unwrap_or_default();
    let feedback = 0.3 + 0.67 * (1.0 - (-f64::from(r.decay_time) / 1.5).exp());
    let damping = (1.0 - f64::from(r.decay_hf_ratio) / 2.0).clamp(0.0, 0.95);
    let nivel_db = (f64::from(r.room) + f64::from(r.reverb_level)) / 100.0;
    // -8 dB (defecto) -> mix ~0.4; 0 dB -> 0.63; -100 dB -> ~0.
    let mix = (10f64.powf(nivel_db / 20.0) / (1.0 + 10f64.powf(nivel_db / 20.0))) as f32;
    (feedback.clamp(0.0, 0.98), damping, mix.clamp(0.0, 0.9))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acota_a_rangos_unity_y_nan_al_defecto() {
        let f = FiltrosFuente {
            low_pass: Some((1.0, 99.0)),
            high_pass: Some((f32::NAN, f32::INFINITY)),
            distortion: Some(2.0),
            reverb: None,
            echo: Some(EchoParams { delay_ms: 1.0, decay_ratio: -1.0, dry_mix: 2.0, wet_mix: f32::NAN }),
        }
        .acotados();
        assert_eq!(f.low_pass, Some((10.0, 10.0)));
        assert_eq!(f.high_pass, Some((5_000.0, 1.0)));
        assert_eq!(f.distortion, Some(1.0));
        assert_eq!(f.echo, Some(EchoParams { delay_ms: 10.0, decay_ratio: 0.0, dry_mix: 1.0, wet_mix: 1.0 }));
    }

    #[test]
    fn distortion_extremos() {
        assert_eq!(distortion_a_kira(0.0), (0.0, 0.0));
        assert_eq!(distortion_a_kira(1.0), (36.0, 1.0));
    }

    #[test]
    fn echo_decay_a_feedback() {
        assert_eq!(echo_feedback_db(0.0), -60.0);
        assert!((echo_feedback_db(0.5) + 6.02).abs() < 0.1);
        assert_eq!(echo_feedback_db(1.0), -0.5, "decayRatio 1 no autooscila");
    }

    #[test]
    fn echo_mix_dry_wet_y_cola() {
        let e = |dry, wet| EchoParams { dry_mix: dry, wet_mix: wet, ..Default::default() };
        assert_eq!(echo_mix_kira(e(1.0, 1.0)), 0.5);
        assert_eq!(echo_mix_kira(e(1.0, 0.0)), 0.0);
        assert_eq!(echo_mix_kira(e(0.0, 1.0)), 1.0);
        assert_eq!(cola_segundos(FiltrosFuente::default()), 0.0);
        let con_eco = FiltrosFuente { echo: Some(EchoParams::default()), ..Default::default() };
        assert_eq!(cola_segundos(con_eco), 5.0, "decay 0.5: 10 ecos de 500ms hasta -60dB");
        let eco_largo = FiltrosFuente { echo: Some(EchoParams { decay_ratio: 1.0, ..Default::default() }), ..Default::default() };
        assert_eq!(cola_segundos(eco_largo), 10.0, "decay 1: cola acotada a 10s");
        let con_reverb = FiltrosFuente { reverb: Some(ReverbParams::default()), ..Default::default() };
        assert!((cola_segundos(con_reverb) - 1.49).abs() < 0.001);
    }

    #[test]
    fn reverb_defecto_unity_es_audible_y_silencio_es_seco() {
        let (fb, damp, mix) = reverb_a_kira(ReverbParams::default());
        assert!(fb > 0.6 && fb < 0.85, "feedback defecto: {fb}");
        assert!(damp > 0.4 && damp < 0.8, "damping defecto: {damp}");
        assert!(mix > 0.2 && mix < 0.6, "mix defecto: {mix}");
        let (_, _, mix_seco) = reverb_a_kira(ReverbParams {
            room: -10_000.0,
            reverb_level: -10_000.0,
            ..Default::default()
        });
        assert!(mix_seco < 0.01, "mix con niveles a -10000: {mix_seco}");
        // decayTime más largo reverbera más (feedback mayor).
        let (fb_corto, _, _) = reverb_a_kira(ReverbParams {
            decay_time: 0.1,
            ..Default::default()
        });
        let (fb_largo, _, _) = reverb_a_kira(ReverbParams {
            decay_time: 20.0,
            ..Default::default()
        });
        assert!(fb_largo > fb_corto + 0.3, "{fb_corto} vs {fb_largo}");
    }
}

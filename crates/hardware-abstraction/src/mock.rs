//! Deterministic hardware simulator.
//!
//! This is not a stub: it is a first-class provider with fixed, documented
//! profiles used by unit tests, CI and demos. Anything produced by the
//! simulator is marked `simulated` in reports so it can never be mistaken for
//! a real measurement.

use devicelab_common::{DeviceClass, Platform};

use crate::model::*;
use crate::{HalError, HardwareProvider};

/// A named device profile with fixed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockProfile {
    HealthyLaptop,
    ThrottlingLaptop,
    WornPhone,
    Desktop,
}

impl MockProfile {
    pub const ALL: [Self; 4] = [
        Self::HealthyLaptop,
        Self::ThrottlingLaptop,
        Self::WornPhone,
        Self::Desktop,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HealthyLaptop => "healthy-laptop",
            Self::ThrottlingLaptop => "throttling-laptop",
            Self::WornPhone => "worn-phone",
            Self::Desktop => "desktop",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|profile| profile.name() == value)
    }
}

/// Local Xorshift PRNG: deterministic jitter without a dependency.
#[derive(Debug, Clone)]
struct Jitter(u64);

impl Jitter {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        // Map into -0.5..0.5
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) - 0.5
    }
}

#[derive(Debug)]
pub struct MockProvider {
    profile: MockProfile,
    jitter: std::sync::Mutex<Jitter>,
}

impl Clone for MockProvider {
    /// Clones the provider *and* its PRNG state, so two clones produce the same
    /// sequence of simulated values.
    fn clone(&self) -> Self {
        let jitter = self.jitter.lock().expect("mock jitter lock").clone();
        Self {
            profile: self.profile,
            jitter: std::sync::Mutex::new(jitter),
        }
    }
}

impl MockProvider {
    #[must_use]
    pub fn new(profile: MockProfile) -> Self {
        Self {
            profile,
            jitter: std::sync::Mutex::new(Jitter(0x9E37_79B9_7F4A_7C15)),
        }
    }

    #[must_use]
    pub const fn profile(&self) -> MockProfile {
        self.profile
    }

    fn jitter(&self, spread: f64) -> f64 {
        let mut guard = self.jitter.lock().expect("mock jitter lock");
        guard.next() * spread
    }
}

impl HardwareProvider for MockProvider {
    fn platform(&self) -> Platform {
        Platform::Linux
    }

    fn system(&self) -> Result<SystemInfo, HalError> {
        let (model, class) = match self.profile {
            MockProfile::HealthyLaptop => ("SimBook 14 (healthy)", DeviceClass::Laptop),
            MockProfile::ThrottlingLaptop => ("SimBook 14 (throttling)", DeviceClass::Laptop),
            MockProfile::WornPhone => ("SimPhone 5 (worn)", DeviceClass::Phone),
            MockProfile::Desktop => ("SimStation Tower", DeviceClass::Desktop),
        };
        Ok(SystemInfo {
            manufacturer: Some("DeviceLab Simulation".into()),
            model: Some(model.into()),
            serial: Some(format!("SIM-{}", self.profile.name().to_uppercase())),
            firmware: Some("sim-fw 0.1".into()),
            os: "DeviceLab simulation provider".into(),
            kernel: Some("sim".into()),
            platform: Platform::Linux,
            device_class: class,
        })
    }

    fn cpu(&self) -> Result<CpuInfo, HalError> {
        let (cores, threads, brand) = match self.profile {
            MockProfile::WornPhone => (8, 8, "SimSoC 888"),
            _ => (8, 16, "SimRyzen 7 7840U"),
        };
        Ok(CpuInfo {
            vendor: Some("DeviceLab Simulation".into()),
            brand: brand.into(),
            architecture: "x86_64".into(),
            physical_cores: cores,
            logical_cores: threads,
            base_mhz: Some(3_300),
            max_mhz: Some(5_100),
            features: vec!["sse4_2".into(), "avx2".into()],
        })
    }

    fn memory(&self) -> Result<MemoryInfo, HalError> {
        let total = match self.profile {
            MockProfile::WornPhone => 6 * 1024 * 1024 * 1024,
            MockProfile::Desktop => 32 * 1024 * 1024 * 1024,
            _ => 16 * 1024 * 1024 * 1024,
        };
        Ok(MemoryInfo {
            total_bytes: total,
            // The simulator reports no decoded per-slot modules: a fixture
            // module would be indistinguishable from a measured one.
            modules: Vec::new(),
            channels: Some(2),
            error_correction: Some(MemoryErrorCorrection::None),
            slots_total: None,
            slots_populated: None,
            modules_source: None,
        })
    }

    fn storage(&self) -> Result<Vec<StorageInfo>, HalError> {
        let (capacity, wear, kind) = match self.profile {
            MockProfile::WornPhone => (128_000_000_000, Some(12.0), StorageKind::SdMmc),
            MockProfile::Desktop => (2_000_000_000_000, Some(1.0), StorageKind::Nvme),
            _ => (953_869_000_000, Some(2.0), StorageKind::Nvme),
        };
        Ok(vec![StorageInfo {
            device: "sim0".into(),
            model: Some("SimStorage X1".into()),
            serial: Some("SIMSTORAGE".into()),
            firmware: Some("1.0".into()),
            capacity_bytes: capacity,
            kind,
            temperature_c: Some(38.0),
            smart: Some(SmartData {
                health: Some("PASSED".into()),
                power_on_hours: Some(1_234),
                unsafe_shutdowns: Some(7),
                media_errors: Some(0),
                wear_percent_used: wear,
                reallocated_sectors: Some(0),
                error_log_entries: Some(0),
                available_spare_percent: Some(100.0),
                critical_warning_raw: Some(0),
                data_units_written: Some(12_345),
                data_units_read: Some(76_543),
                source: "simulation".into(),
            }),
        }])
    }

    fn battery(&self) -> Result<Option<BatteryInfo>, HalError> {
        let info = match self.profile {
            MockProfile::Desktop => return Ok(None),
            MockProfile::HealthyLaptop => BatteryInfo {
                device: "BAT0".into(),
                design_capacity_mwh: Some(60_000.0),
                full_charge_capacity_mwh: Some(57_500.0),
                charge_cycles: Some(42),
                voltage_mv: Some(11_800.0),
                temperature_c: Some(30.0),
                current_ma: Some(-450.0),
                status: BatteryStatus::Discharging,
                source: "simulation".into(),
            },
            MockProfile::ThrottlingLaptop => BatteryInfo {
                device: "BAT0".into(),
                design_capacity_mwh: Some(60_000.0),
                full_charge_capacity_mwh: Some(49_000.0),
                charge_cycles: Some(410),
                voltage_mv: Some(11_600.0),
                temperature_c: Some(31.0),
                current_ma: Some(-700.0),
                status: BatteryStatus::Discharging,
                source: "simulation".into(),
            },
            MockProfile::WornPhone => BatteryInfo {
                device: "BAT0".into(),
                design_capacity_mwh: Some(5_000.0),
                full_charge_capacity_mwh: Some(3_900.0),
                charge_cycles: Some(950),
                voltage_mv: Some(3_900.0),
                temperature_c: Some(32.0),
                current_ma: Some(-380.0),
                status: BatteryStatus::Discharging,
                source: "simulation".into(),
            },
        };
        Ok(Some(info))
    }

    fn gpu(&self) -> Result<Vec<GpuInfo>, HalError> {
        let model = match self.profile {
            MockProfile::Desktop => "SimGPU RX 9000",
            MockProfile::WornPhone => "SimGPU Mobile",
            _ => "SimGPU Integrated",
        };
        Ok(vec![GpuInfo {
            vendor: Some("DeviceLab Simulation".into()),
            model: Some(model.into()),
            vram_bytes: Some(8 * 1024 * 1024 * 1024),
            driver: Some("sim-driver 1.0".into()),
            pci_id: Some("1002:7480".into()),
        }])
    }

    fn display(&self) -> Result<Option<DisplayInfo>, HalError> {
        Ok(Some(match self.profile {
            MockProfile::WornPhone => DisplayInfo {
                width: 1170,
                height: 2532,
                refresh_hz: Some(60.0),
                hdr: false,
                name: Some("SimPhone panel".into()),
                refresh_min_hz: Some(60.0),
                refresh_max_hz: Some(120.0),
                preferred_refresh_hz: Some(120.0),
                color_depth_bpc: Some(8),
                physical_width_mm: Some(68),
                physical_height_mm: Some(149),
                panel_manufactured_year: Some(2021),
            },
            _ => DisplayInfo {
                width: 1920,
                height: 1200,
                refresh_hz: Some(60.0),
                hdr: false,
                name: Some("SimPanel".into()),
                refresh_min_hz: Some(48.0),
                refresh_max_hz: Some(60.0),
                preferred_refresh_hz: Some(60.0),
                color_depth_bpc: Some(8),
                physical_width_mm: Some(302),
                physical_height_mm: Some(189),
                panel_manufactured_year: Some(2023),
            },
        }))
    }

    fn thermal(&self) -> Result<Vec<ThermalReading>, HalError> {
        let jitter = self.jitter(1.0);
        let base = match self.profile {
            MockProfile::HealthyLaptop => 48.0,
            MockProfile::ThrottlingLaptop => 88.0,
            MockProfile::WornPhone => 41.0,
            MockProfile::Desktop => 55.0,
        };
        Ok(vec![
            ThermalReading {
                sensor: "cpu-package".into(),
                temp_c: base + jitter,
            },
            ThermalReading {
                sensor: "nvme".into(),
                temp_c: 38.0 + jitter * 0.5,
            },
        ])
    }

    fn cpu_frequency(&self) -> Result<CpuFrequencyInfo, HalError> {
        let (cores, current, max, rated, governor, driver) = match self.profile {
            MockProfile::HealthyLaptop => (16, 1_200, 5_100, 5_100, "schedutil", "amd-pstate"),
            MockProfile::ThrottlingLaptop => (16, 1_200, 3_200, 5_100, "schedutil", "amd-pstate"),
            MockProfile::WornPhone => (8, 900, 2_400, 2_400, "schedutil", "cpu-freq"),
            MockProfile::Desktop => (16, 3_600, 5_100, 5_100, "performance", "intel_pstate"),
        };
        let cores = (0..cores)
            .map(|cpu| CoreFrequency {
                cpu,
                current_mhz: current + (cpu % 3) * 100,
                min_mhz: Some(400),
                max_mhz: Some(max),
                rated_max_mhz: Some(rated),
            })
            .collect();
        Ok(CpuFrequencyInfo {
            governor: Some(governor.into()),
            driver: Some(driver.into()),
            cores,
            source: "simulation".into(),
        })
    }

    fn memory_errors(&self) -> Result<MemoryErrorCounts, HalError> {
        if self.profile == MockProfile::WornPhone {
            return Err(HalError::unsupported(
                "memory error counters (phones do not expose EDAC)",
            ));
        }
        Ok(MemoryErrorCounts {
            correctable: 0,
            uncorrectable: 0,
            controllers: 2,
            source: "simulation".into(),
        })
    }

    fn storage_smart(&self) -> Result<Vec<StorageSmart>, HalError> {
        let devices = self.storage()?;
        Ok(devices
            .into_iter()
            .filter_map(|device| {
                let smart = device.smart?;
                Some(StorageSmart {
                    device: device.device,
                    temperature_c: device.temperature_c,
                    smart,
                })
            })
            .collect())
    }

    fn fans(&self) -> Result<Vec<FanReading>, HalError> {
        // A desktop tower keeps its fans exposed; the phone profile models a
        // passively cooled device, where an error (not a zero) is honest.
        if self.profile == MockProfile::WornPhone {
            return Err(HalError::unsupported("fan sensors (passively cooled)"));
        }
        let rpm = match self.profile {
            MockProfile::ThrottlingLaptop => 0,
            _ => 2_400 + u32::from(self.profile as u8) * 50,
        };
        Ok(vec![
            FanReading {
                sensor: "cpu_fan".into(),
                rpm,
            },
            FanReading {
                sensor: "gpu_fan".into(),
                rpm: rpm.saturating_sub(300),
            },
        ])
    }

    fn network(&self) -> Result<Vec<NetworkInterface>, HalError> {
        Ok(vec![
            NetworkInterface {
                name: "lo".into(),
                kind: LinkKind::Loopback,
                state: "UNKNOWN".into(),
                speed_mbps: None,
                mac_redacted: true,
            },
            NetworkInterface {
                name: "eth0".into(),
                kind: LinkKind::Ethernet,
                state: "UP".into(),
                speed_mbps: Some(1_000),
                mac_redacted: true,
            },
        ])
    }

    fn audio(&self) -> Result<Vec<AudioDevice>, HalError> {
        Ok(vec![
            AudioDevice {
                name: "Sim Speakers".into(),
                direction: "OUTPUT".into(),
            },
            AudioDevice {
                name: "Sim Microphone".into(),
                direction: "INPUT".into(),
            },
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_deterministic() {
        for profile in MockProfile::ALL {
            let first = MockProvider::new(profile).cpu().unwrap();
            let second = MockProvider::new(profile).cpu().unwrap();
            assert_eq!(first, second);
        }
    }

    #[test]
    fn desktop_has_no_battery() {
        let provider = MockProvider::new(MockProfile::Desktop);
        assert_eq!(provider.battery().unwrap(), None);
        assert_eq!(
            provider.system().unwrap().device_class,
            DeviceClass::Desktop
        );
    }

    #[test]
    fn worn_phone_battery_is_degraded() {
        let provider = MockProvider::new(MockProfile::WornPhone);
        let battery = provider.battery().unwrap().expect("battery");
        let health = battery.health_ratio().expect("health");
        assert!(health < 0.8, "health {health}");
    }

    #[test]
    fn throttling_profile_runs_hot() {
        let provider = MockProvider::new(MockProfile::ThrottlingLaptop);
        let hottest = provider
            .thermal()
            .unwrap()
            .into_iter()
            .map(|reading| reading.temp_c)
            .fold(f64::MIN, f64::max);
        assert!(hottest > 85.0, "hottest {hottest}");
    }

    #[test]
    fn frequency_profiles_are_deterministic_and_throttling_is_capped() {
        for profile in MockProfile::ALL {
            let first = MockProvider::new(profile).cpu_frequency().unwrap();
            let second = MockProvider::new(profile).cpu_frequency().unwrap();
            assert_eq!(first, second);
            assert!(!first.cores.is_empty());
        }
        let throttling = MockProvider::new(MockProfile::ThrottlingLaptop)
            .cpu_frequency()
            .unwrap();
        assert!(
            throttling
                .cores
                .iter()
                .all(|core| core.max_mhz.unwrap() < core.rated_max_mhz.unwrap())
        );
    }

    #[test]
    fn worn_phone_has_no_edac_counters() {
        let phone = MockProvider::new(MockProfile::WornPhone);
        assert!(phone.memory_errors().is_err());
        let desktop = MockProvider::new(MockProfile::Desktop);
        assert_eq!(desktop.memory_errors().unwrap().uncorrectable, 0);
    }

    #[test]
    fn fan_profiles_are_deterministic() {
        for profile in MockProfile::ALL {
            let first = MockProvider::new(profile).fans();
            let second = MockProvider::new(profile).fans();
            assert_eq!(first, second, "{profile:?}");
        }
        let throttling = MockProvider::new(MockProfile::ThrottlingLaptop)
            .fans()
            .unwrap();
        assert!(
            throttling.iter().any(|fan| fan.rpm == 0),
            "the throttling profile models a stalled fan"
        );
    }

    #[test]
    fn smart_reports_match_enumerated_devices() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let devices = provider.storage().unwrap();
        let reports = provider.storage_smart().unwrap();
        assert_eq!(reports.len(), devices.len());
        assert_eq!(reports[0].device, devices[0].device);
        assert_eq!(reports[0].smart.health.as_deref(), Some("PASSED"));
    }

    #[test]
    fn profile_names_round_trip() {
        for profile in MockProfile::ALL {
            assert_eq!(MockProfile::parse(profile.name()), Some(profile));
        }
        assert_eq!(MockProfile::parse("nope"), None);
    }
}

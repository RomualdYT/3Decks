//! WASAPI endpoints for direct commands and the persistent level monitor.
use super::{apartment::ComApartment, monitor::Signal};
use crate::platform::audio::Output;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, ERole, IMMNotificationClient,
    IMMNotificationClient_Impl,
};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PropVariantClear, PropVariantToString,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::{PCWSTR, implement};

unsafe fn endpoint_id(device: &IMMDevice) -> Result<String, String> {
    let id = unsafe { device.GetId() }.map_err(|error| error.to_string())?;
    let value = unsafe { id.to_string() }.map_err(|error| error.to_string());
    unsafe { CoTaskMemFree(Some(id.0.cast())) };
    value
}

fn endpoint_name(device: &IMMDevice) -> Result<String, String> {
    let store: IPropertyStore =
        unsafe { device.OpenPropertyStore(STGM_READ) }.map_err(|error| error.to_string())?;
    let mut value: PROPVARIANT =
        unsafe { store.GetValue(&PKEY_Device_FriendlyName) }.map_err(|error| error.to_string())?;
    let mut buffer = [0_u16; 512];
    let result =
        unsafe { PropVariantToString(&value, &mut buffer) }.map_err(|error| error.to_string());
    unsafe { PropVariantClear(&mut value) }.map_err(|error| error.to_string())?;
    result?;
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    Ok(String::from_utf16_lossy(&buffer[..length]))
}

pub fn enumerate() -> Result<Vec<Output>, String> {
    let _apartment = ComApartment::enter()?;
    let enumerator = enumerator()?;
    let current = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .ok()
        .and_then(|device| unsafe { endpoint_id(&device).ok() });
    let devices = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        .map_err(|error| error.to_string())?;
    let count = unsafe { devices.GetCount() }.map_err(|error| error.to_string())?;
    let mut outputs = Vec::with_capacity(count as usize);
    for index in 0..count {
        let device = unsafe { devices.Item(index) }.map_err(|error| error.to_string())?;
        let Ok(id) = (unsafe { endpoint_id(&device) }) else {
            continue;
        };
        let Ok(name) = endpoint_name(&device) else {
            continue;
        };
        if !name.trim().is_empty() {
            outputs.push(Output {
                is_default: current.as_deref() == Some(id.as_str()),
                id,
                name,
            });
        }
    }
    outputs.sort_by(|left, right| {
        right
            .is_default
            .cmp(&left.is_default)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(outputs)
}

fn with_endpoint<T>(
    flow: EDataFlow,
    operation: impl FnOnce(&IAudioEndpointVolume) -> Result<T, String>,
) -> Result<T, String> {
    let _apartment = ComApartment::enter()?;
    let enumerator = enumerator()?;
    operation(&endpoint(&enumerator, flow)?)
}

fn enumerator() -> Result<IMMDeviceEnumerator, String> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|error| error.to_string())
}

fn endpoint(
    devices: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> Result<IAudioEndpointVolume, String> {
    let device = unsafe { devices.GetDefaultAudioEndpoint(flow, eMultimedia) }
        .map_err(|error| error.to_string())?;
    unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|error| error.to_string())
}

type Level = Result<(u8, bool), String>;

fn read_level(endpoint: &IAudioEndpointVolume) -> Level {
    let volume =
        unsafe { endpoint.GetMasterVolumeLevelScalar() }.map_err(|error| error.to_string())?;
    let muted = unsafe { endpoint.GetMute() }.map_err(|error| error.to_string())?;
    Ok((
        (volume.clamp(0.0, 1.0) * 100.0).round() as u8,
        muted.as_bool(),
    ))
}

fn effective((volume, muted): (u8, bool)) -> u8 {
    if muted { 0 } else { volume }
}

pub fn output_state() -> Level {
    with_endpoint(eRender, read_level)
}

pub fn input_volume() -> Result<u8, String> {
    with_endpoint(eCapture, read_level).map(effective)
}

pub fn set_output_volume(value: u8) -> Result<(), String> {
    with_endpoint(eRender, |endpoint| {
        unsafe { endpoint.SetMasterVolumeLevelScalar(f32::from(value) / 100.0, std::ptr::null()) }
            .map_err(|error| error.to_string())
    })
}

pub fn set_output_muted(value: bool) -> Result<(), String> {
    with_endpoint(eRender, |endpoint| {
        unsafe { endpoint.SetMute(value, std::ptr::null()) }.map_err(|error| error.to_string())
    })
}

pub fn set_input_volume(value: u8) -> Result<(), String> {
    with_endpoint(eCapture, |endpoint| {
        if value > 0 {
            unsafe {
                endpoint.SetMasterVolumeLevelScalar(f32::from(value) / 100.0, std::ptr::null())
            }
            .map_err(|error| error.to_string())?;
        }
        unsafe { endpoint.SetMute(value == 0, std::ptr::null()) }.map_err(|error| error.to_string())
    })
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeEvents(Signal);

impl IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        self.0.mark();
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceEvents(Signal);

impl IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.0.mark();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.0.mark();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.0.mark();
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        _: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if role == eMultimedia {
            self.0.mark();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> windows::core::Result<()> {
        if *key == PKEY_Device_FriendlyName {
            self.0.mark();
        }
        Ok(())
    }
}

struct Endpoint {
    volume: IAudioEndpointVolume,
    callback: Option<IAudioEndpointVolumeCallback>,
    last: Option<(Instant, (u8, bool))>,
}

impl Endpoint {
    fn open(
        devices: &IMMDeviceEnumerator,
        flow: EDataFlow,
        signal: Signal,
    ) -> Result<Self, String> {
        let volume = endpoint(devices, flow)?;
        let events: IAudioEndpointVolumeCallback = VolumeEvents(signal).into();
        let callback = unsafe { volume.RegisterControlChangeNotify(&events) }
            .ok()
            .map(|_| events);
        Ok(Self {
            volume,
            callback,
            last: None,
        })
    }

    fn sample(&mut self, force: bool) -> Level {
        if !force && self.callback.is_some() {
            if let Some((at, level)) = self.last {
                if at.elapsed() < Duration::from_secs(10) {
                    return Ok(level);
                }
            }
        }
        let level = read_level(&self.volume)?;
        self.last = Some((Instant::now(), level));
        Ok(level)
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Some(events) = self.callback.take() {
            let _ = unsafe { self.volume.UnregisterControlChangeNotify(&events) };
        }
    }
}

pub(super) struct Monitor {
    devices: Option<IMMDeviceEnumerator>,
    callback: Option<IMMNotificationClient>,
    topology: Signal,
    levels: Signal,
    output: Option<Endpoint>,
    input: Option<Endpoint>,
    last_bind: Option<Instant>,
}

impl Monitor {
    pub fn new(wake: &Arc<Notify>) -> Self {
        Self {
            devices: None,
            callback: None,
            topology: Signal::new(wake),
            levels: Signal::new(wake),
            output: None,
            input: None,
            last_bind: None,
        }
    }

    pub fn refresh_devices(&mut self) -> bool {
        let interval = if self.callback.is_some() { 60 } else { 5 };
        if !self.topology.take()
            && self
                .last_bind
                .is_some_and(|t| t.elapsed() < Duration::from_secs(interval))
        {
            return false;
        }
        self.last_bind = Some(Instant::now());
        self.output = None;
        self.input = None;
        self.unregister();
        self.devices = enumerator().ok();
        if let Some(devices) = &self.devices {
            let events: IMMNotificationClient = DeviceEvents(self.topology.clone()).into();
            if unsafe { devices.RegisterEndpointNotificationCallback(&events) }.is_ok() {
                self.callback = Some(events);
            }
            self.output = Endpoint::open(devices, eRender, self.levels.clone()).ok();
            self.input = Endpoint::open(devices, eCapture, self.levels.clone()).ok();
        }
        true
    }

    pub fn read(&mut self, force: bool) -> (Level, Result<u8, String>) {
        let refresh = self.levels.take() || force;
        let mut sample = |endpoint: &mut Option<Endpoint>| {
            let Some(device) = endpoint else {
                return Err("No default audio device".into());
            };
            let result = device.sample(refresh);
            if result.is_err() {
                self.last_bind = None;
            }
            result
        };
        (
            sample(&mut self.output),
            sample(&mut self.input).map(effective),
        )
    }

    fn unregister(&mut self) {
        if let (Some(devices), Some(callback)) = (&self.devices, self.callback.take()) {
            let _ = unsafe { devices.UnregisterEndpointNotificationCallback(&callback) };
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.unregister();
    }
}

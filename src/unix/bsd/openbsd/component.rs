// Take a look at the license at the top of the repository in the LICENSE file.

// Temperatures come from the kernel's hardware sensors, the `hw.sensors.*.temp*` entries
// `sysctl hw.sensors` shows: CPU (`cpu0.temp0`), ACPI thermal zones (`acpitz0.temp0`), drives...

use super::ffi;
use super::utils::{c_buf_to_utf8_str, get_sys_value};
use crate::{Component, Error};

pub(crate) struct ComponentInner {
    /// The sensor device's number, `<dev>` in `hw.sensors.<dev>.<type>.<numt>`.
    dev: libc::c_int,
    /// The sensor's number among its device's temperature sensors.
    numt: libc::c_int,
    component_id: String,
    label: String,
    temperature: Option<f32>,
    max: Option<f32>,
    pub(crate) updated: bool,
}

impl ComponentInner {
    pub(crate) fn temperature(&self) -> Option<f32> {
        self.temperature
    }

    pub(crate) fn max(&self) -> Option<f32> {
        self.max
    }

    pub(crate) fn critical(&self) -> Option<f32> {
        None
    }

    pub(crate) fn id(&self) -> Option<&str> {
        Some(&self.component_id)
    }

    pub(crate) fn label(&self) -> &str {
        &self.label
    }

    pub(crate) fn refresh(&mut self) {
        self.set_temperature(
            unsafe { get_sensor(self.dev, self.numt) }
                .as_ref()
                .and_then(temperature),
        );
    }

    fn set_temperature(&mut self, temperature: Option<f32>) {
        self.temperature = temperature;
        if let Some(temperature) = temperature
            && self.max.is_none_or(|max| temperature > max)
        {
            self.max = Some(temperature);
        }
    }
}

/// `hw.sensors.<dev>`: the sensor device, or the error: `ENXIO` for a number no device has
/// (devices can detach), `ENOENT` past the last device.
unsafe fn get_sensor_device(dev: libc::c_int) -> Result<ffi::sensordev, libc::c_int> {
    let mib = [libc::CTL_HW, ffi::HW_SENSORS, dev];
    let mut sensordev: ffi::sensordev = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<ffi::sensordev>();
    let ret = unsafe {
        libc::sysctl(
            mib.as_ptr(),
            mib.len() as _,
            &mut sensordev as *mut _ as *mut _,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if ret != 0 {
        Err(std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::ENOENT))
    } else if len != std::mem::size_of::<ffi::sensordev>() {
        sysinfo_debug!("unexpected `struct sensordev` size: {len}");
        Err(libc::EINVAL)
    } else {
        Ok(sensordev)
    }
}

/// `hw.sensors.<dev>.temp<numt>`.
unsafe fn get_sensor(dev: libc::c_int, numt: libc::c_int) -> Option<ffi::sensor> {
    let mut sensor: ffi::sensor = unsafe { std::mem::zeroed() };
    unsafe {
        get_sys_value(
            &[libc::CTL_HW, ffi::HW_SENSORS, dev, ffi::SENSOR_TEMP, numt],
            &mut sensor,
        )
        .then_some(sensor)
    }
}

/// The sensor's value in °C, or `None` if the kernel marks it invalid or unknown.
fn temperature(sensor: &ffi::sensor) -> Option<f32> {
    if sensor.flags & (ffi::SENSOR_FINVALID | ffi::SENSOR_FUNKNOWN) != 0 {
        return None;
    }
    // Micro-kelvins.
    Some((sensor.value - 273_150_000) as f32 / 1_000_000.)
}

pub(crate) struct ComponentsInner {
    pub(crate) components: Vec<Component>,
}

impl ComponentsInner {
    pub(crate) fn new() -> Result<Self, Error> {
        Ok(Self {
            components: Vec::with_capacity(4),
        })
    }

    pub(crate) fn list(&self) -> &[Component] {
        &self.components
    }

    pub(crate) fn list_mut(&mut self) -> &mut [Component] {
        &mut self.components
    }

    /// Walks the sensor devices the way `sysctl(8)` does.
    pub(crate) fn refresh(&mut self) {
        for dev in 0.. {
            let sensordev = match unsafe { get_sensor_device(dev) } {
                Ok(sensordev) => sensordev,
                Err(libc::ENXIO) => continue,
                Err(_) => break,
            };
            let Some(xname) = c_buf_to_utf8_str(&sensordev.xname) else {
                continue;
            };
            for numt in 0..sensordev.maxnumt[ffi::SENSOR_TEMP as usize] {
                let Some(sensor) = (unsafe { get_sensor(dev, numt) }) else {
                    continue;
                };
                let component_id = format!("{xname}.temp{numt}");
                let value = temperature(&sensor);

                if let Some(component) = self
                    .components
                    .iter_mut()
                    .find(|c| c.inner.component_id == component_id)
                {
                    let component = &mut component.inner;
                    component.dev = dev;
                    component.numt = numt;
                    component.set_temperature(value);
                    component.updated = true;
                } else {
                    let label = match c_buf_to_utf8_str(&sensor.desc) {
                        Some(desc) if !desc.is_empty() => format!("{component_id} ({desc})"),
                        _ => component_id.clone(),
                    };
                    self.components.push(Component {
                        inner: ComponentInner {
                            dev,
                            numt,
                            component_id,
                            label,
                            temperature: value,
                            max: value,
                            updated: true,
                        },
                    });
                }
            }
        }
    }
}

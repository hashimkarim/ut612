//! Python bindings over the `ut612` crate.

use std::sync::Mutex;
use std::time::Duration;

use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyTimeoutError, PyValueError};
use pyo3::prelude::*;
use serde::Serialize;
use ut612::{Error, Frame};

create_exception!(
    ut612,
    Ut612Error,
    PyException,
    "A failure talking to the meter."
);

fn to_py(err: Error) -> PyErr {
    match err {
        Error::Silent => PyTimeoutError::new_err(err.to_string()),
        _ => Ut612Error::new_err(err.to_string()),
    }
}

/// The name used in the JSON output.
fn name(of: impl Serialize) -> Option<String> {
    let value = serde_json::to_value(of).ok()?;
    value.as_str().map(String::from)
}

/// One value on the display.
#[pyclass(module = "ut612", frozen, get_all)]
struct Value {
    /// "Ls", "Lp", "Cs", "Cp", "Rs", "Rp", "DCR", "D", "Q", "ESR", "theta" or None.
    quantity: Option<String>,
    /// "number", "overload" (OL), "dashes", "blank", "off", "error", "pass",
    /// "fail", "open" or "short".
    state: String,
    /// In plain ohms, henries, farads, percent or degrees. None unless the
    /// state is "number".
    value: Option<f64>,
    /// "ohm", "henry", "farad", "percent", "degree", or None for D and Q.
    unit: Option<String>,
    /// As on the display: "4.700 nF", "OL".
    text: String,
}

impl From<&ut612::Shown> for Value {
    fn from(shown: &ut612::Shown) -> Self {
        Self {
            quantity: name(shown.quantity),
            state: name(shown.state).unwrap_or_default(),
            value: shown.value,
            unit: name(shown.unit),
            text: shown.text.clone(),
        }
    }
}

#[pymethods]
impl Value {
    fn __repr__(&self) -> String {
        let quantity = self.quantity.as_deref().unwrap_or("-");
        format!("<Value {quantity} {}>", self.text)
    }
}

/// One reading: both lines of the display.
#[pyclass(module = "ut612", frozen)]
struct Reading(ut612::Reading);

#[pymethods]
impl Reading {
    /// The large value: L, C, R or DCR.
    #[getter]
    fn primary(&self) -> Value {
        (&self.0.primary).into()
    }
    /// The small value: D, Q, ESR, Rp or theta.
    #[getter]
    fn secondary(&self) -> Value {
        (&self.0.secondary).into()
    }
    /// Test frequency in Hz; None for DC resistance.
    #[getter]
    fn frequency(&self) -> Option<u32> {
        self.0.frequency
    }
    /// The meter chose between L, C and R itself.
    #[getter]
    fn auto_lcr(&self) -> bool {
        self.0.auto_lcr
    }
    /// The value is frozen, not live.
    #[getter]
    fn hold(&self) -> bool {
        self.0.hold
    }
    /// Relative mode: `secondary` is the deviation from a reference.
    #[getter]
    fn relative(&self) -> bool {
        self.0.relative
    }
    /// Open/short calibration is running.
    #[getter]
    fn calibrating(&self) -> bool {
        self.0.calibrating
    }
    /// Sorting mode: `primary` is pass or fail, `secondary` the part.
    #[getter]
    fn sorting(&self) -> bool {
        self.0.sorting
    }
    /// The 17 bytes this came from.
    #[getter]
    fn frame(&self) -> &[u8] {
        &self.0.frame
    }
    fn __str__(&self) -> String {
        self.0.to_string()
    }
    fn __repr__(&self) -> String {
        format!("<Reading {}>", self.0)
    }
}

/// A connected meter. Use as a context manager to close it on exit:
///
///     with Meter() as meter:
///         print(meter.read())
#[pyclass(module = "ut612")]
struct Meter(Mutex<Option<ut612::Meter>>);

impl Meter {
    fn with(
        &self,
        py: Python<'_>,
        read: fn(&mut ut612::Meter) -> ut612::Result<ut612::Reading>,
    ) -> PyResult<Reading> {
        py.detach(|| {
            let mut guard = self
                .0
                .lock()
                .map_err(|_| Ut612Error::new_err("meter lock poisoned"))?;
            let meter = guard
                .as_mut()
                .ok_or_else(|| Ut612Error::new_err("meter is closed"))?;
            read(meter).map(Reading).map_err(to_py)
        })
    }
}

#[pymethods]
impl Meter {
    /// Opens the meter at `path`, such as "/dev/hidraw3", or the only one
    /// connected. `timeout` is how many seconds to wait for a reading.
    #[new]
    #[pyo3(signature = (path = None, timeout = 3.0))]
    fn new(path: Option<&str>, timeout: f64) -> PyResult<Self> {
        let timeout = Duration::try_from_secs_f64(timeout)
            .map_err(|e| PyValueError::new_err(format!("timeout: {e}")))?;
        let mut meter = match path {
            Some(path) => ut612::Meter::open_path(path),
            None => ut612::Meter::open(),
        }
        .map_err(to_py)?;
        meter.set_timeout(timeout);
        Ok(Self(Mutex::new(Some(meter))))
    }

    /// A fresh reading: drops what arrived earlier and waits for the next one.
    /// Raises TimeoutError if the meter sends nothing.
    fn read(&self, py: Python<'_>) -> PyResult<Reading> {
        self.with(py, ut612::Meter::read)
    }

    /// The reading after the previous one, for following the meter without
    /// gaps. If the caller was slow, this can be an old one.
    fn next_reading(&self, py: Python<'_>) -> PyResult<Reading> {
        self.with(py, ut612::Meter::next_reading)
    }

    /// Closes the meter. Further reads raise Ut612Error.
    fn close(&self, py: Python<'_>) {
        // Another thread can be reading with the lock held.
        py.detach(|| {
            if let Ok(mut guard) = self.0.lock() {
                guard.take();
            }
        });
    }

    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __exit__(&self, py: Python<'_>, _t: Py<PyAny>, _v: Py<PyAny>, _tb: Py<PyAny>) -> bool {
        self.close(py);
        false
    }
}

/// Decodes a saved frame of 17 bytes. Needs no meter.
#[pyfunction]
fn decode(frame: &[u8]) -> PyResult<Reading> {
    let frame: &Frame = frame
        .try_into()
        .map_err(|_| PyValueError::new_err("a frame is 17 bytes"))?;
    ut612::Reading::decode(frame).map(Reading).map_err(to_py)
}

/// Paths of the connected devices that could be a UT612.
#[pyfunction]
fn devices() -> PyResult<Vec<String>> {
    ut612::devices().map_err(to_py)
}

#[pymodule(name = "ut612")]
fn python_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Meter>()?;
    m.add_class::<Reading>()?;
    m.add_class::<Value>()?;
    m.add_function(wrap_pyfunction!(decode, m)?)?;
    m.add_function(wrap_pyfunction!(devices, m)?)?;
    m.add("Ut612Error", m.py().get_type::<Ut612Error>())?;
    Ok(())
}

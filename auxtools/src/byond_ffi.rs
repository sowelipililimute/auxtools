// https://github.com/tgstation/rust-g/tree/2e9b7724ba81894863d77fd1d27a2e24b79d67bf
//
// MIT License
//
// Copyright (c) 2018 Bjorn Neergaard, /tg/station contributors
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use std::{
	ffi::{CStr, CString},
	os::raw::{c_char, c_int},
	slice,
	sync::{Mutex, PoisonError}
};

static EMPTY_STRING: c_char = 0;
static RETURN_STRING: Mutex<Option<CString>> = Mutex::new(None);

pub unsafe fn parse_args(argc: c_int, argv: *const *const c_char) -> Vec<String> {
	if argc <= 0 || argv.is_null() {
		return Vec::new();
	}
	unsafe { slice::from_raw_parts(argv, argc as usize) }
		.iter()
		.map(|&arg| match arg.is_null() {
			true => String::new(),
			false => unsafe { CStr::from_ptr(arg) }.to_string_lossy().into_owned()
		})
		.collect()
}

pub unsafe fn byond_return(value: Option<Vec<u8>>) -> *const c_char {
	match value {
		None => &EMPTY_STRING,
		Some(vec) if vec.is_empty() => &EMPTY_STRING,
		Some(vec) => {
			let cstring = match CString::new(vec) {
				Ok(s) => s,
				Err(e) => {
					let (pos, mut vec) = (e.nul_position(), e.into_vec());
					vec.truncate(pos);
					CString::new(vec).unwrap_or_default()
				}
			};
			let mut returned = RETURN_STRING.lock().unwrap_or_else(PoisonError::into_inner);
			returned.insert(cstring).as_ptr()
		}
	}
}

pub trait FfiOutput {
	fn into_bytes(self) -> Option<Vec<u8>>;
}

impl FfiOutput for () {
	fn into_bytes(self) -> Option<Vec<u8>> {
		None
	}
}

impl FfiOutput for String {
	fn into_bytes(self) -> Option<Vec<u8>> {
		Some(self.into_bytes())
	}
}

impl FfiOutput for &str {
	fn into_bytes(self) -> Option<Vec<u8>> {
		Some(self.as_bytes().to_vec())
	}
}

impl FfiOutput for Vec<u8> {
	fn into_bytes(self) -> Option<Vec<u8>> {
		Some(self)
	}
}

impl FfiOutput for &[u8] {
	fn into_bytes(self) -> Option<Vec<u8>> {
		Some(self.to_vec())
	}
}

impl<T: FfiOutput> FfiOutput for Option<T> {
	fn into_bytes(self) -> Option<Vec<u8>> {
		self.and_then(FfiOutput::into_bytes)
	}
}

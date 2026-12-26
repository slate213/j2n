pub const RUNTIME: &str = r##"
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::ptr::null_mut;
use std::sync::{Mutex, Once, OnceLock};

pub type jboolean = u8;
pub type jbyte = i8;
pub type jchar = u16;
pub type jshort = i16;
pub type jint = i32;
pub type jlong = i64;
pub type jfloat = f32;
pub type jdouble = f64;
pub type jsize = jint;
pub type jobject = *mut c_void;
pub type jclass = jobject;
pub type jstring = jobject;
pub type jarray = jobject;
pub type jthrowable = jobject;
pub type jmethodID = *mut c_void;
pub type jfieldID = *mut c_void;

#[repr(C)]
#[derive(Copy, Clone)]
pub union JValue {
    pub z: u8,
    pub b: i8,
    pub c: u16,
    pub s: i16,
    pub i: i32,
    pub j: i64,
    pub f: f32,
    pub d: f64,
    pub l: jobject,
}
pub type jvalue = JValue;

#[inline] fn jv_z(v: u8) -> JValue { JValue { z: v } }
#[inline] fn jv_b(v: i8) -> JValue { JValue { b: v } }
#[inline] fn jv_c(v: u16) -> JValue { JValue { c: v } }
#[inline] fn jv_s(v: i16) -> JValue { JValue { s: v } }
#[inline] fn jv_i(v: i32) -> JValue { JValue { i: v } }
#[inline] fn jv_j(v: i64) -> JValue { JValue { j: v } }
#[inline] fn jv_f(v: f32) -> JValue { JValue { f: v } }
#[inline] fn jv_d(v: f64) -> JValue { JValue { d: v } }
#[inline] fn jv_l(v: jobject) -> JValue { JValue { l: v } }

#[derive(Copy, Clone)]
pub enum V {
    I(i32),
    L(i64),
    F(f32),
    D(f64),
    R(jobject),
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Kind {
    Void,
    Boolean,
    Byte,
    Char,
    Short,
    Int,
    Long,
    Float,
    Double,
    Ref,
}

#[inline] fn vi(v: V) -> i32 { match v { V::I(x) => x, _ => 0 } }
#[inline] fn vl(v: V) -> i64 { match v { V::L(x) => x, _ => 0 } }
#[inline] fn vf(v: V) -> f32 { match v { V::F(x) => x, _ => 0.0 } }
#[inline] fn vd(v: V) -> f64 { match v { V::D(x) => x, _ => 0.0 } }
#[inline] fn vr(v: V) -> jobject { match v { V::R(x) => x, _ => null_mut() } }

#[repr(C)]
pub struct JniEnv {
    pub functions: *const *const c_void,
}

const F_FindClass: usize = 6;
const F_Throw: usize = 13;
const F_ThrowNew: usize = 14;
const F_ExceptionOccurred: usize = 15;
const F_ExceptionClear: usize = 17;
const F_NewGlobalRef: usize = 21;
const F_DeleteGlobalRef: usize = 22;
const F_DeleteLocalRef: usize = 23;
const F_NewLocalRef: usize = 25;
const F_IsSameObject: usize = 24;
const F_AllocObject: usize = 27;
const F_NewObjectA: usize = 30;
const F_IsInstanceOf: usize = 32;
const F_GetMethodID: usize = 33;
const F_CallObjectMethodA: usize = 36;
const F_CallBooleanMethodA: usize = 39;
const F_CallByteMethodA: usize = 42;
const F_CallCharMethodA: usize = 45;
const F_CallShortMethodA: usize = 48;
const F_CallIntMethodA: usize = 51;
const F_CallLongMethodA: usize = 54;
const F_CallFloatMethodA: usize = 57;
const F_CallDoubleMethodA: usize = 60;
const F_CallVoidMethodA: usize = 63;
const F_CallNonvirtualObjectMethodA: usize = 66;
const F_CallNonvirtualBooleanMethodA: usize = 69;
const F_CallNonvirtualByteMethodA: usize = 72;
const F_CallNonvirtualCharMethodA: usize = 75;
const F_CallNonvirtualShortMethodA: usize = 78;
const F_CallNonvirtualIntMethodA: usize = 81;
const F_CallNonvirtualLongMethodA: usize = 84;
const F_CallNonvirtualFloatMethodA: usize = 87;
const F_CallNonvirtualDoubleMethodA: usize = 90;
const F_CallNonvirtualVoidMethodA: usize = 93;
const F_GetFieldID: usize = 94;
const F_GetStaticMethodID: usize = 113;
const F_CallStaticObjectMethodA: usize = 116;
const F_CallStaticBooleanMethodA: usize = 119;
const F_CallStaticByteMethodA: usize = 122;
const F_CallStaticCharMethodA: usize = 125;
const F_CallStaticShortMethodA: usize = 128;
const F_CallStaticIntMethodA: usize = 131;
const F_CallStaticLongMethodA: usize = 134;
const F_CallStaticFloatMethodA: usize = 137;
const F_CallStaticDoubleMethodA: usize = 140;
const F_CallStaticVoidMethodA: usize = 143;
const F_GetStaticFieldID: usize = 144;
const F_NewStringUTF: usize = 167;
const F_GetArrayLength: usize = 171;
const F_NewObjectArray: usize = 172;
const F_GetObjectArrayElement: usize = 173;
const F_SetObjectArrayElement: usize = 174;
const F_NewBooleanArray: usize = 175;
const F_NewByteArray: usize = 176;
const F_NewCharArray: usize = 177;
const F_NewShortArray: usize = 178;
const F_NewIntArray: usize = 179;
const F_NewLongArray: usize = 180;
const F_NewFloatArray: usize = 181;
const F_NewDoubleArray: usize = 182;
const F_GetBooleanArrayRegion: usize = 199;
const F_GetByteArrayRegion: usize = 200;
const F_GetCharArrayRegion: usize = 201;
const F_GetShortArrayRegion: usize = 202;
const F_GetIntArrayRegion: usize = 203;
const F_GetLongArrayRegion: usize = 204;
const F_GetFloatArrayRegion: usize = 205;
const F_GetDoubleArrayRegion: usize = 206;
const F_SetBooleanArrayRegion: usize = 207;
const F_SetByteArrayRegion: usize = 208;
const F_SetCharArrayRegion: usize = 209;
const F_SetShortArrayRegion: usize = 210;
const F_SetIntArrayRegion: usize = 211;
const F_SetLongArrayRegion: usize = 212;
const F_SetFloatArrayRegion: usize = 213;
const F_SetDoubleArrayRegion: usize = 214;
const F_MonitorEnter: usize = 217;
const F_MonitorExit: usize = 218;
const F_NewWeakGlobalRef: usize = 226;
const F_DeleteWeakGlobalRef: usize = 227;
const F_ExceptionCheck: usize = 228;

const F_GetBooleanField: usize = 96;
const F_GetByteField: usize = 97;
const F_GetCharField: usize = 98;
const F_GetShortField: usize = 99;
const F_GetIntField: usize = 100;
const F_GetLongField: usize = 101;
const F_GetFloatField: usize = 102;
const F_GetDoubleField: usize = 103;
const F_GetObjectField: usize = 95;
const F_SetObjectField: usize = 104;
const F_SetBooleanField: usize = 105;
const F_SetByteField: usize = 106;
const F_SetCharField: usize = 107;
const F_SetShortField: usize = 108;
const F_SetIntField: usize = 109;
const F_SetLongField: usize = 110;
const F_SetFloatField: usize = 111;
const F_SetDoubleField: usize = 112;
const F_GetStaticObjectField: usize = 145;
const F_GetStaticBooleanField: usize = 146;
const F_GetStaticByteField: usize = 147;
const F_GetStaticCharField: usize = 148;
const F_GetStaticShortField: usize = 149;
const F_GetStaticIntField: usize = 150;
const F_GetStaticLongField: usize = 151;
const F_GetStaticFloatField: usize = 152;
const F_GetStaticDoubleField: usize = 153;
const F_SetStaticObjectField: usize = 154;
const F_SetStaticBooleanField: usize = 155;
const F_SetStaticByteField: usize = 156;
const F_SetStaticCharField: usize = 157;
const F_SetStaticShortField: usize = 158;
const F_SetStaticIntField: usize = 159;
const F_SetStaticLongField: usize = 160;
const F_SetStaticFloatField: usize = 161;
const F_SetStaticDoubleField: usize = 162;

macro_rules! jni_fn {
    ($env:expr, $idx:expr, $ty:ty) => {{
        let p = *(*$env).functions.add($idx);
        std::mem::transmute::<*const c_void, $ty>(p)
    }};
}

unsafe fn find_class_raw(env: *mut JniEnv, name: &[u8]) -> jclass {
    type F = unsafe extern "system" fn(*mut JniEnv, *const c_char) -> jclass;
    let f = jni_fn!(env, F_FindClass, F);
    f(env, name.as_ptr() as *const c_char)
}

unsafe fn find_class(env: *mut JniEnv, name: &[u8]) -> jclass {
    static CLASS_CACHE: OnceLock<Mutex<HashMap<Vec<u8>, usize>>> = OnceLock::new();
    let key = if name.last() == Some(&0) {
        &name[..name.len() - 1]
    } else {
        name
    };
    let cache = CLASS_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&p) = guard.get(key) {
            return p as jclass;
        }
    }
    let mut owned;
    let cbytes = if name.last() == Some(&0) {
        name
    } else {
        owned = name.to_vec();
        owned.push(0);
        &owned[..]
    };
    let local = find_class_raw(env, cbytes);
    if local.is_null() {
        return null_mut();
    }
    let global = new_global_ref(env, local);
    delete_local_ref(env, local);
    if global.is_null() {
        return null_mut();
    }
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let existing = *guard.entry(key.to_vec()).or_insert(global as usize);
    existing as jclass
}

unsafe fn exception_check(env: *mut JniEnv) -> bool {
    type F = unsafe extern "system" fn(*mut JniEnv) -> u8;
    let f = jni_fn!(env, F_ExceptionCheck, F);
    f(env) != 0
}

unsafe fn exception_occurred(env: *mut JniEnv) -> jthrowable {
    type F = unsafe extern "system" fn(*mut JniEnv) -> jthrowable;
    let f = jni_fn!(env, F_ExceptionOccurred, F);
    f(env)
}

unsafe fn exception_clear(env: *mut JniEnv) {
    type F = unsafe extern "system" fn(*mut JniEnv);
    let f = jni_fn!(env, F_ExceptionClear, F);
    f(env);
}

unsafe fn throw_obj(env: *mut JniEnv, obj: jthrowable) -> i32 {
    type F = unsafe extern "system" fn(*mut JniEnv, jthrowable) -> i32;
    let f = jni_fn!(env, F_Throw, F);
    f(env, obj)
}

unsafe fn throw_new_raw(env: *mut JniEnv, cls: jclass, msg: *const c_char) -> i32 {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass, *const c_char) -> i32;
    let f = jni_fn!(env, F_ThrowNew, F);
    f(env, cls, msg)
}

unsafe fn throw_class(env: *mut JniEnv, cls_name: &[u8], msg: *const c_char) {
    let cls = find_class(env, cls_name);
    if !cls.is_null() {
        throw_new_raw(env, cls, msg);
    }
}

unsafe fn throw_npe(env: *mut JniEnv) {
    throw_class(env, b"java/lang/NullPointerException\0", std::ptr::null());
}

unsafe fn throw_aioobe(env: *mut JniEnv) {
    throw_class(env, b"java/lang/ArrayIndexOutOfBoundsException\0", std::ptr::null());
}

unsafe fn throw_div_zero(env: *mut JniEnv) {
    throw_class(env, b"java/lang/ArithmeticException\0", b"/ by zero\0".as_ptr() as *const c_char);
}

unsafe fn throw_cce(env: *mut JniEnv) {
    throw_class(env, b"java/lang/ClassCastException\0", std::ptr::null());
}

unsafe fn throw_neg_array(env: *mut JniEnv) {
    throw_class(env, b"java/lang/NegativeArraySizeException\0", std::ptr::null());
}

unsafe fn throw_athrow(env: *mut JniEnv, obj: jobject) {
    if obj.is_null() {
        throw_npe(env);
    } else {
        throw_obj(env, obj);
    }
}

unsafe fn alloc_object(env: *mut JniEnv, cls: jclass) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass) -> jobject;
    let f = jni_fn!(env, F_AllocObject, F);
    f(env, cls)
}

unsafe fn is_same_object(env: *mut JniEnv, a: jobject, b: jobject) -> bool {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject, jobject) -> u8;
    let f = jni_fn!(env, F_IsSameObject, F);
    f(env, a, b) != 0
}

unsafe fn is_instance_of(env: *mut JniEnv, obj: jobject, cls: jclass) -> bool {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject, jclass) -> u8;
    let f = jni_fn!(env, F_IsInstanceOf, F);
    f(env, obj, cls) != 0
}

unsafe fn get_method_id(env: *mut JniEnv, cls: jclass, name: &[u8], sig: &[u8]) -> jmethodID {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass, *const c_char, *const c_char) -> jmethodID;
    let f = jni_fn!(env, F_GetMethodID, F);
    f(env, cls, name.as_ptr() as *const c_char, sig.as_ptr() as *const c_char)
}

unsafe fn get_static_method_id(env: *mut JniEnv, cls: jclass, name: &[u8], sig: &[u8]) -> jmethodID {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass, *const c_char, *const c_char) -> jmethodID;
    let f = jni_fn!(env, F_GetStaticMethodID, F);
    f(env, cls, name.as_ptr() as *const c_char, sig.as_ptr() as *const c_char)
}

unsafe fn get_field_id(env: *mut JniEnv, cls: jclass, name: &[u8], sig: &[u8]) -> jfieldID {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass, *const c_char, *const c_char) -> jfieldID;
    let f = jni_fn!(env, F_GetFieldID, F);
    f(env, cls, name.as_ptr() as *const c_char, sig.as_ptr() as *const c_char)
}

unsafe fn get_static_field_id(env: *mut JniEnv, cls: jclass, name: &[u8], sig: &[u8]) -> jfieldID {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass, *const c_char, *const c_char) -> jfieldID;
    let f = jni_fn!(env, F_GetStaticFieldID, F);
    f(env, cls, name.as_ptr() as *const c_char, sig.as_ptr() as *const c_char)
}

unsafe fn new_string_utf_raw(env: *mut JniEnv, utf: &[u8]) -> jstring {
    type F = unsafe extern "system" fn(*mut JniEnv, *const c_char) -> jstring;
    let f = jni_fn!(env, F_NewStringUTF, F);
    if utf.last() == Some(&0) {
        return f(env, utf.as_ptr() as *const c_char);
    }
    let mut buf = Vec::with_capacity(utf.len() + 1);
    buf.extend_from_slice(utf);
    buf.push(0);
    f(env, buf.as_ptr() as *const c_char)
}

unsafe fn new_global_ref(env: *mut JniEnv, obj: jobject) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject) -> jobject;
    let f = jni_fn!(env, F_NewGlobalRef, F);
    f(env, obj)
}

unsafe fn delete_local_ref(env: *mut JniEnv, obj: jobject) {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject);
    let f = jni_fn!(env, F_DeleteLocalRef, F);
    f(env, obj);
}

unsafe fn delete_global_ref(env: *mut JniEnv, obj: jobject) {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject);
    let f = jni_fn!(env, F_DeleteGlobalRef, F);
    f(env, obj);
}

unsafe fn new_weak_global_ref(env: *mut JniEnv, obj: jobject) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject) -> jobject;
    let f = jni_fn!(env, F_NewWeakGlobalRef, F);
    f(env, obj)
}

unsafe fn delete_weak_global_ref(env: *mut JniEnv, obj: jobject) {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject);
    let f = jni_fn!(env, F_DeleteWeakGlobalRef, F);
    f(env, obj);
}

unsafe fn new_local_ref(env: *mut JniEnv, obj: jobject) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject) -> jobject;
    let f = jni_fn!(env, F_NewLocalRef, F);
    f(env, obj)
}

unsafe fn intern_string(env: *mut JniEnv, utf_nul: &[u8]) -> jobject {
    static CACHE: OnceLock<Mutex<HashMap<Vec<u8>, usize>>> = OnceLock::new();
    let key = &utf_nul[..utf_nul.len() - 1];
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = guard.get(key) {
        return *p as jobject;
    }
    let local = new_string_utf_raw(env, utf_nul);
    if local.is_null() {
        return null_mut();
    }
    let global = new_global_ref(env, local);
    delete_local_ref(env, local);
    if global.is_null() {
        return null_mut();
    }
    guard.insert(key.to_vec(), global as usize);
    global
}

unsafe fn find_class_slice(env: *mut JniEnv, name: &[u8]) -> jclass {
    let mut buf = name.to_vec();
    buf.push(0);
    find_class(env, &buf)
}

#[inline]
fn call_kind_offset(kind: Kind) -> usize {
    match kind {
        Kind::Ref => 0,
        Kind::Boolean => 1,
        Kind::Byte => 2,
        Kind::Char => 3,
        Kind::Short => 4,
        Kind::Int => 5,
        Kind::Long => 6,
        Kind::Float => 7,
        Kind::Double => 8,
        Kind::Void => 9,
    }
}

unsafe fn call_virtual_raw(env: *mut JniEnv, obj: jobject, mid: jmethodID, args: *const JValue, kind: Kind) -> V {
    let idx = 36 + call_kind_offset(kind) * 3;
    if kind == Kind::Void {
        type F = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue);
        let f = jni_fn!(env, idx, F);
        f(env, obj, mid, args);
        return V::I(0);
    }
    type FObj = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> jobject;
    type FZ = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> u8;
    type FB = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> i8;
    type FC = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> u16;
    type FS = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> i16;
    type FI = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> i32;
    type FJ = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> i64;
    type FF = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> f32;
    type FD = unsafe extern "system" fn(*mut JniEnv, jobject, jmethodID, *const JValue) -> f64;
    match kind {
        Kind::Ref => V::R(jni_fn!(env, idx, FObj)(env, obj, mid, args)),
        Kind::Boolean => V::I((jni_fn!(env, idx, FZ)(env, obj, mid, args)) as i32),
        Kind::Byte => V::I((jni_fn!(env, idx, FB)(env, obj, mid, args)) as i32),
        Kind::Char => V::I((jni_fn!(env, idx, FC)(env, obj, mid, args)) as i32),
        Kind::Short => V::I((jni_fn!(env, idx, FS)(env, obj, mid, args)) as i32),
        Kind::Int => V::I(jni_fn!(env, idx, FI)(env, obj, mid, args)),
        Kind::Long => V::L(jni_fn!(env, idx, FJ)(env, obj, mid, args)),
        Kind::Float => V::F(jni_fn!(env, idx, FF)(env, obj, mid, args)),
        Kind::Double => V::D(jni_fn!(env, idx, FD)(env, obj, mid, args)),
        Kind::Void => unreachable!(),
    }
}

unsafe fn call_nonvirtual_raw(env: *mut JniEnv, obj: jobject, cls: jclass, mid: jmethodID, args: *const JValue, kind: Kind) -> V {
    let idx = 66 + call_kind_offset(kind) * 3;
    if kind == Kind::Void {
        type F = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue);
        let f = jni_fn!(env, idx, F);
        f(env, obj, cls, mid, args);
        return V::I(0);
    }
    type FObj = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> jobject;
    type FZ = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> u8;
    type FB = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> i8;
    type FC = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> u16;
    type FS = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> i16;
    type FI = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> i32;
    type FJ = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> i64;
    type FF = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> f32;
    type FD = unsafe extern "system" fn(*mut JniEnv, jobject, jclass, jmethodID, *const JValue) -> f64;
    match kind {
        Kind::Ref => V::R(jni_fn!(env, idx, FObj)(env, obj, cls, mid, args)),
        Kind::Boolean => V::I((jni_fn!(env, idx, FZ)(env, obj, cls, mid, args)) as i32),
        Kind::Byte => V::I((jni_fn!(env, idx, FB)(env, obj, cls, mid, args)) as i32),
        Kind::Char => V::I((jni_fn!(env, idx, FC)(env, obj, cls, mid, args)) as i32),
        Kind::Short => V::I((jni_fn!(env, idx, FS)(env, obj, cls, mid, args)) as i32),
        Kind::Int => V::I(jni_fn!(env, idx, FI)(env, obj, cls, mid, args)),
        Kind::Long => V::L(jni_fn!(env, idx, FJ)(env, obj, cls, mid, args)),
        Kind::Float => V::F(jni_fn!(env, idx, FF)(env, obj, cls, mid, args)),
        Kind::Double => V::D(jni_fn!(env, idx, FD)(env, obj, cls, mid, args)),
        Kind::Void => unreachable!(),
    }
}

unsafe fn call_static_raw(env: *mut JniEnv, cls: jclass, mid: jmethodID, args: *const JValue, kind: Kind) -> V {
    let idx = 116 + call_kind_offset(kind) * 3;
    if kind == Kind::Void {
        type F = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue);
        let f = jni_fn!(env, idx, F);
        f(env, cls, mid, args);
        return V::I(0);
    }
    type FObj = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> jobject;
    type FZ = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> u8;
    type FB = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> i8;
    type FC = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> u16;
    type FS = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> i16;
    type FI = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> i32;
    type FJ = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> i64;
    type FF = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> f32;
    type FD = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> f64;
    match kind {
        Kind::Ref => V::R(jni_fn!(env, idx, FObj)(env, cls, mid, args)),
        Kind::Boolean => V::I((jni_fn!(env, idx, FZ)(env, cls, mid, args)) as i32),
        Kind::Byte => V::I((jni_fn!(env, idx, FB)(env, cls, mid, args)) as i32),
        Kind::Char => V::I((jni_fn!(env, idx, FC)(env, cls, mid, args)) as i32),
        Kind::Short => V::I((jni_fn!(env, idx, FS)(env, cls, mid, args)) as i32),
        Kind::Int => V::I(jni_fn!(env, idx, FI)(env, cls, mid, args)),
        Kind::Long => V::L(jni_fn!(env, idx, FJ)(env, cls, mid, args)),
        Kind::Float => V::F(jni_fn!(env, idx, FF)(env, cls, mid, args)),
        Kind::Double => V::D(jni_fn!(env, idx, FD)(env, cls, mid, args)),
        Kind::Void => unreachable!(),
    }
}

unsafe fn jni_invoke_virtual(env: *mut JniEnv, obj: jobject, cls_name: &[u8], name: &[u8], sig: &[u8], ret: Kind, args: &[JValue]) -> V {
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return V::I(0);
    }
    let mid = get_method_id(env, cls, name, sig);
    if mid.is_null() {
        return V::I(0);
    }
    call_virtual_raw(env, obj, mid, args.as_ptr(), ret)
}

unsafe fn jni_invoke_special(env: *mut JniEnv, obj: jobject, cls_name: &[u8], name: &[u8], sig: &[u8], ret: Kind, args: &[JValue]) -> V {
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return V::I(0);
    }
    let mid = get_method_id(env, cls, name, sig);
    if mid.is_null() {
        return V::I(0);
    }
    if name == b"<init>\0" {
        return call_nonvirtual_raw(env, obj, cls, mid, args.as_ptr(), Kind::Void);
    }
    call_nonvirtual_raw(env, obj, cls, mid, args.as_ptr(), ret)
}

unsafe fn jni_invoke_static(env: *mut JniEnv, cls_name: &[u8], name: &[u8], sig: &[u8], ret: Kind, args: &[JValue]) -> V {
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return V::I(0);
    }
    let mid = get_static_method_id(env, cls, name, sig);
    if mid.is_null() {
        return V::I(0);
    }
    call_static_raw(env, cls, mid, args.as_ptr(), ret)
}

#[inline]
fn field_kind_offset(kind: Kind) -> usize {
    match kind {
        Kind::Ref => 0,
        Kind::Boolean => 1,
        Kind::Byte => 2,
        Kind::Char => 3,
        Kind::Short => 4,
        Kind::Int => 5,
        Kind::Long => 6,
        Kind::Float => 7,
        Kind::Double => 8,
        Kind::Void => 0,
    }
}

unsafe fn field_get_raw(env: *mut JniEnv, target: jobject, fid: jfieldID, kind: Kind, is_static: bool) -> V {
    let base = if is_static { 145 } else { 95 };
    let idx = base + field_kind_offset(kind);
    type FObj = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> jobject;
    type FZ = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> u8;
    type FB = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> i8;
    type FC = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> u16;
    type FS = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> i16;
    type FI = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> i32;
    type FJ = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> i64;
    type FF = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> f32;
    type FD = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID) -> f64;
    match kind {
        Kind::Ref => V::R(jni_fn!(env, idx, FObj)(env, target, fid)),
        Kind::Boolean => V::I((jni_fn!(env, idx, FZ)(env, target, fid)) as i32),
        Kind::Byte => V::I((jni_fn!(env, idx, FB)(env, target, fid)) as i32),
        Kind::Char => V::I((jni_fn!(env, idx, FC)(env, target, fid)) as i32),
        Kind::Short => V::I((jni_fn!(env, idx, FS)(env, target, fid)) as i32),
        Kind::Int => V::I(jni_fn!(env, idx, FI)(env, target, fid)),
        Kind::Long => V::L(jni_fn!(env, idx, FJ)(env, target, fid)),
        Kind::Float => V::F(jni_fn!(env, idx, FF)(env, target, fid)),
        Kind::Double => V::D(jni_fn!(env, idx, FD)(env, target, fid)),
        Kind::Void => V::I(0),
    }
}

unsafe fn field_set_raw(env: *mut JniEnv, target: jobject, fid: jfieldID, kind: Kind, value: V, is_static: bool) {
    let base = if is_static { 154 } else { 104 };
    let idx = base + field_kind_offset(kind);
    type FObj = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, jobject);
    type FZ = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, u8);
    type FB = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, i8);
    type FC = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, u16);
    type FS = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, i16);
    type FI = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, i32);
    type FJ = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, i64);
    type FF = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, f32);
    type FD = unsafe extern "system" fn(*mut JniEnv, jobject, jfieldID, f64);
    match kind {
        Kind::Ref => jni_fn!(env, idx, FObj)(env, target, fid, vr(value)),
        Kind::Boolean => jni_fn!(env, idx, FZ)(env, target, fid, vi(value) as u8),
        Kind::Byte => jni_fn!(env, idx, FB)(env, target, fid, vi(value) as i8),
        Kind::Char => jni_fn!(env, idx, FC)(env, target, fid, vi(value) as u16),
        Kind::Short => jni_fn!(env, idx, FS)(env, target, fid, vi(value) as i16),
        Kind::Int => jni_fn!(env, idx, FI)(env, target, fid, vi(value)),
        Kind::Long => jni_fn!(env, idx, FJ)(env, target, fid, vl(value)),
        Kind::Float => jni_fn!(env, idx, FF)(env, target, fid, vf(value)),
        Kind::Double => jni_fn!(env, idx, FD)(env, target, fid, vd(value)),
        Kind::Void => {}
    }
}

const MOVED_FIELDS: &[(&[u8], &[u8], &[u8])] = &[];

unsafe fn clinit_dispatch(_env: *mut JniEnv, _owner: &[u8], _cls: jclass) {}

#[derive(Clone)]
enum StoredV {
    I(i32),
    J(i64),
    F(f32),
    D(f64),
    R(usize),
}

struct FieldBucket {
    owner: usize,
    cells: HashMap<Vec<u8>, StoredV>,
}

static FIELD_STORE: OnceLock<Mutex<Vec<FieldBucket>>> = OnceLock::new();

#[inline] fn trim_nul(b: &[u8]) -> &[u8] {
    if b.last() == Some(&0) { &b[..b.len() - 1] } else { b }
}

#[inline]
fn with_field_key<R>(owner: &[u8], name: &[u8], sig: &[u8], f: impl FnOnce(&[u8]) -> R) -> R {
    let owner = trim_nul(owner);
    let name = trim_nul(name);
    let sig = trim_nul(sig);
    let len = owner.len() + name.len() + sig.len() + 2;
    let mut buf = [0u8; 128];
    if len <= buf.len() {
        let mut p = 0;
        buf[p..p + owner.len()].copy_from_slice(owner);
        p += owner.len();
        buf[p] = 0;
        p += 1;
        buf[p..p + name.len()].copy_from_slice(name);
        p += name.len();
        buf[p] = 0;
        p += 1;
        buf[p..p + sig.len()].copy_from_slice(sig);
        p += sig.len();
        f(&buf[..p])
    } else {
        let mut k = Vec::with_capacity(len);
        k.extend_from_slice(owner);
        k.push(0);
        k.extend_from_slice(name);
        k.push(0);
        k.extend_from_slice(sig);
        f(&k)
    }
}

#[inline] fn default_v(kind: Kind) -> V {
    match kind {
        Kind::Long => V::L(0),
        Kind::Float => V::F(0.0),
        Kind::Double => V::D(0.0),
        Kind::Ref => V::R(null_mut()),
        _ => V::I(0),
    }
}

unsafe fn moved_field(owner: &[u8], name: &[u8], sig: &[u8]) -> bool {
    MOVED_FIELDS
        .binary_search(&(trim_nul(owner), trim_nul(name), trim_nul(sig)))
        .is_ok()
}

unsafe fn field_store_cleanup(env: *mut JniEnv, shard: &mut Vec<FieldBucket>) {
    shard.retain(|b| {
        let weak = b.owner as jobject;
        if is_same_object(env, weak, null_mut()) {
            for v in b.cells.values() {
                if let StoredV::R(r) = v {
                    if *r != 0 {
                        delete_global_ref(env, *r as jobject);
                    }
                }
            }
            delete_weak_global_ref(env, weak);
            false
        } else {
            true
        }
    });
}

unsafe fn field_store_get(env: *mut JniEnv, owner: jobject, key: &[u8], kind: Kind) -> V {
    if owner.is_null() {
        return default_v(kind);
    }
    let store = FIELD_STORE.get_or_init(|| Mutex::new(Vec::new()));
    let guard = store.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(bucket) = guard.iter().find(|b| is_same_object(env, b.owner as jobject, owner)) {
        if let Some(cell) = bucket.cells.get(key) {
            return match cell {
                StoredV::I(x) => V::I(*x),
                StoredV::J(x) => V::L(*x),
                StoredV::F(x) => V::F(*x),
                StoredV::D(x) => V::D(*x),
                StoredV::R(r) => V::R(if *r == 0 { null_mut() } else { new_local_ref(env, *r as jobject) }),
            };
        }
    }
    default_v(kind)
}

unsafe fn field_store_put(env: *mut JniEnv, owner: jobject, key: &[u8], kind: Kind, value: V) {
    if owner.is_null() {
        return;
    }
    let stored = match kind {
        Kind::Long => StoredV::J(vl(value)),
        Kind::Float => StoredV::F(vf(value)),
        Kind::Double => StoredV::D(vd(value)),
        Kind::Ref => {
            let r = vr(value);
            StoredV::R(if r.is_null() { 0 } else { new_global_ref(env, r) as usize })
        }
        _ => StoredV::I(vi(value)),
    };
    let store = FIELD_STORE.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    let pos = if let Some(i) = guard.iter().position(|b| is_same_object(env, b.owner as jobject, owner)) {
        i
    } else {
        field_store_cleanup(env, &mut guard);
        let weak = new_weak_global_ref(env, owner);
        if weak.is_null() {
            if let StoredV::R(r) = stored {
                if r != 0 {
                    delete_global_ref(env, r as jobject);
                }
            }
            return;
        }
        guard.push(FieldBucket { owner: weak as usize, cells: HashMap::new() });
        guard.len() - 1
    };
    if let Some(old) = guard[pos].cells.insert(key.to_vec(), stored) {
        if let StoredV::R(r) = old {
            if r != 0 {
                delete_global_ref(env, r as jobject);
            }
        }
    }
}

unsafe fn jni_get_field(env: *mut JniEnv, obj: jobject, cls_name: &[u8], name: &[u8], sig: &[u8], kind: Kind) -> V {
    if moved_field(cls_name, name, sig) {
        return with_field_key(cls_name, name, sig, |key| field_store_get(env, obj, key, kind));
    }
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return V::I(0);
    }
    let fid = get_field_id(env, cls, name, sig);
    if fid.is_null() {
        return V::I(0);
    }
    field_get_raw(env, obj, fid, kind, false)
}

unsafe fn jni_put_field(env: *mut JniEnv, obj: jobject, cls_name: &[u8], name: &[u8], sig: &[u8], kind: Kind, value: V) {
    if moved_field(cls_name, name, sig) {
        with_field_key(cls_name, name, sig, |key| field_store_put(env, obj, key, kind, value));
        return;
    }
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return;
    }
    let fid = get_field_id(env, cls, name, sig);
    if fid.is_null() {
        return;
    }
    field_set_raw(env, obj, fid, kind, value, false)
}

unsafe fn jni_get_static(env: *mut JniEnv, cls_name: &[u8], name: &[u8], sig: &[u8], kind: Kind) -> V {
    if moved_field(cls_name, name, sig) {
        let cls = find_class_raw(env, cls_name);
        if cls.is_null() {
            return default_v(kind);
        }
        clinit_dispatch(env, trim_nul(cls_name), cls);
        let r = with_field_key(cls_name, name, sig, |key| field_store_get(env, cls, key, kind));
        delete_local_ref(env, cls);
        return r;
    }
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return V::I(0);
    }
    clinit_dispatch(env, trim_nul(cls_name), cls);
    let fid = get_static_field_id(env, cls, name, sig);
    if fid.is_null() {
        return V::I(0);
    }
    field_get_raw(env, cls, fid, kind, true)
}

unsafe fn jni_put_static(env: *mut JniEnv, cls_name: &[u8], name: &[u8], sig: &[u8], kind: Kind, value: V) {
    if moved_field(cls_name, name, sig) {
        let cls = find_class_raw(env, cls_name);
        if cls.is_null() {
            return;
        }
        clinit_dispatch(env, trim_nul(cls_name), cls);
        with_field_key(cls_name, name, sig, |key| field_store_put(env, cls, key, kind, value));
        delete_local_ref(env, cls);
        return;
    }
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return;
    }
    clinit_dispatch(env, trim_nul(cls_name), cls);
    let fid = get_static_field_id(env, cls, name, sig);
    if fid.is_null() {
        return;
    }
    field_set_raw(env, cls, fid, kind, value, true)
}

unsafe fn array_length(env: *mut JniEnv, arr: jobject) -> i32 {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject) -> i32;
    let f = jni_fn!(env, F_GetArrayLength, F);
    f(env, arr)
}

unsafe fn new_object_array(env: *mut JniEnv, len: i32, elem_cls: jclass, init: jobject) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, i32, jclass, jobject) -> jobject;
    let f = jni_fn!(env, F_NewObjectArray, F);
    f(env, len, elem_cls, init)
}

unsafe fn array_region_get(env: *mut JniEnv, arr: jobject, idx: i32, kind: Kind) -> V {
    match kind {
        Kind::Ref => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32) -> jobject;
            let f = jni_fn!(env, F_GetObjectArrayElement, F);
            V::R(f(env, arr, idx))
        }
        Kind::Boolean => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut u8);
            let mut v: u8 = 0;
            jni_fn!(env, F_GetBooleanArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::I(v as i32)
        }
        Kind::Byte => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut i8);
            let mut v: i8 = 0;
            jni_fn!(env, F_GetByteArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::I(v as i32)
        }
        Kind::Char => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut u16);
            let mut v: u16 = 0;
            jni_fn!(env, F_GetCharArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::I(v as i32)
        }
        Kind::Short => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut i16);
            let mut v: i16 = 0;
            jni_fn!(env, F_GetShortArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::I(v as i32)
        }
        Kind::Int => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut i32);
            let mut v: i32 = 0;
            jni_fn!(env, F_GetIntArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::I(v)
        }
        Kind::Long => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut i64);
            let mut v: i64 = 0;
            jni_fn!(env, F_GetLongArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::L(v)
        }
        Kind::Float => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut f32);
            let mut v: f32 = 0.0;
            jni_fn!(env, F_GetFloatArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::F(v)
        }
        Kind::Double => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *mut f64);
            let mut v: f64 = 0.0;
            jni_fn!(env, F_GetDoubleArrayRegion, F)(env, arr, idx, 1, &mut v);
            V::D(v)
        }
        Kind::Void => V::I(0),
    }
}

unsafe fn array_region_set(env: *mut JniEnv, arr: jobject, idx: i32, kind: Kind, value: V) {
    match kind {
        Kind::Ref => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, jobject);
            let f = jni_fn!(env, F_SetObjectArrayElement, F);
            f(env, arr, idx, vr(value));
        }
        Kind::Boolean => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const u8);
            let v = vi(value) as u8;
            jni_fn!(env, F_SetBooleanArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Byte => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const i8);
            let v = vi(value) as i8;
            jni_fn!(env, F_SetByteArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Char => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const u16);
            let v = vi(value) as u16;
            jni_fn!(env, F_SetCharArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Short => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const i16);
            let v = vi(value) as i16;
            jni_fn!(env, F_SetShortArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Int => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const i32);
            let v = vi(value);
            jni_fn!(env, F_SetIntArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Long => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const i64);
            let v = vl(value);
            jni_fn!(env, F_SetLongArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Float => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const f32);
            let v = vf(value);
            jni_fn!(env, F_SetFloatArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Double => {
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, i32, *const f64);
            let v = vd(value);
            jni_fn!(env, F_SetDoubleArrayRegion, F)(env, arr, idx, 1, &v);
        }
        Kind::Void => {}
    }
}

unsafe fn jni_array_load(env: *mut JniEnv, arr: jobject, idx: i32, kind: Kind) -> V {
    array_region_get(env, arr, idx, kind)
}

unsafe fn jni_array_store(env: *mut JniEnv, arr: jobject, idx: i32, kind: Kind, value: V) {
    array_region_set(env, arr, idx, kind, value);
}

unsafe fn new_primitive_array_raw(env: *mut JniEnv, atype: u8, len: i32) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, i32) -> jobject;
    let idx = match atype {
        4 => F_NewBooleanArray,
        5 => F_NewCharArray,
        6 => F_NewFloatArray,
        7 => F_NewDoubleArray,
        8 => F_NewByteArray,
        9 => F_NewShortArray,
        10 => F_NewIntArray,
        11 => F_NewLongArray,
        _ => return null_mut(),
    };
    let f = jni_fn!(env, idx, F);
    f(env, len)
}

unsafe fn new_array_by_primitive_char(env: *mut JniEnv, c: u8, len: i32) -> jobject {
    let atype = match c {
        b'Z' => 4,
        b'C' => 5,
        b'F' => 6,
        b'D' => 7,
        b'B' => 8,
        b'S' => 9,
        b'I' => 10,
        b'J' => 11,
        _ => return null_mut(),
    };
    new_primitive_array_raw(env, atype, len)
}

unsafe fn jni_new_primitive_array(env: *mut JniEnv, atype: u8, count: i32) -> jobject {
    if count < 0 {
        throw_neg_array(env);
        return null_mut();
    }
    new_primitive_array_raw(env, atype, count)
}

unsafe fn jni_anewarray(env: *mut JniEnv, elem_name: &[u8], count: i32) -> jobject {
    if count < 0 {
        throw_neg_array(env);
        return null_mut();
    }
    let cls = find_class(env, elem_name);
    if cls.is_null() {
        return null_mut();
    }
    new_object_array(env, count, cls, null_mut())
}

unsafe fn multi_array(env: *mut JniEnv, desc: &[u8], dims: &[i32]) -> jobject {
    if desc.is_empty() || desc[0] != b'[' || dims.is_empty() {
        return null_mut();
    }
    let n = dims[0];
    if n < 0 {
        throw_neg_array(env);
        return null_mut();
    }
    let component = &desc[1..];
    if component.is_empty() {
        return null_mut();
    }
    if dims.len() > 1 {
        if component[0] != b'[' {
            return null_mut();
        }
        let cls = find_class_slice(env, component);
        if cls.is_null() {
            return null_mut();
        }
        let arr = new_object_array(env, n, cls, null_mut());
        if arr.is_null() {
            return null_mut();
        }
        for i in 0..n {
            let sub = multi_array(env, component, &dims[1..]);
            if exception_check(env) {
                return null_mut();
            }
            type F = unsafe extern "system" fn(*mut JniEnv, jobject, i32, jobject);
            jni_fn!(env, F_SetObjectArrayElement, F)(env, arr, i, sub);
            if exception_check(env) {
                return null_mut();
            }
        }
        arr
    } else if component[0] == b'[' || component[0] == b'L' {
        let cls = if component[0] == b'L' && component.last() == Some(&b';') {
            find_class_slice(env, &component[1..component.len() - 1])
        } else {
            find_class_slice(env, component)
        };
        if cls.is_null() {
            return null_mut();
        }
        new_object_array(env, n, cls, null_mut())
    } else {
        new_array_by_primitive_char(env, component[0], n)
    }
}

unsafe fn jni_multi_array(env: *mut JniEnv, desc: &[u8], dims: &[i32]) -> jobject {
    multi_array(env, desc, dims)
}

unsafe fn jni_checkcast(env: *mut JniEnv, obj: jobject, cls_name: &[u8]) -> bool {
    if obj.is_null() {
        return true;
    }
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return true;
    }
    is_instance_of(env, obj, cls)
}

unsafe fn jni_instanceof(env: *mut JniEnv, obj: jobject, cls_name: &[u8]) -> bool {
    if obj.is_null() {
        return false;
    }
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        return false;
    }
    is_instance_of(env, obj, cls)
}

unsafe fn jni_monitor_enter(env: *mut JniEnv, obj: jobject) {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject) -> i32;
    jni_fn!(env, F_MonitorEnter, F)(env, obj);
}

unsafe fn jni_monitor_exit(env: *mut JniEnv, obj: jobject) {
    type F = unsafe extern "system" fn(*mut JniEnv, jobject) -> i32;
    jni_fn!(env, F_MonitorExit, F)(env, obj);
}

unsafe fn jni_catch_matches(env: *mut JniEnv, ex: jthrowable, cls_name: &[u8]) -> bool {
    let cls = find_class(env, cls_name);
    if cls.is_null() {
        exception_clear(env);
        return false;
    }
    let r = is_instance_of(env, ex, cls);
    if exception_check(env) {
        exception_clear(env);
        return false;
    }
    r
}

#[inline]
fn without_nul(b: &[u8]) -> &[u8] {
    if b.last() == Some(&0) {
        &b[..b.len() - 1]
    } else {
        b
    }
}

enum ConcatSeg<'a> {
    Lit(&'a [u8]),
    Arg(usize, Kind),
}

struct RecordComp<'a> {
    name: &'a [u8],
    sig: &'a [u8],
    kind: Kind,
}

unsafe fn new_object_raw(env: *mut JniEnv, cls: jclass, mid: jmethodID, args: &[JValue]) -> jobject {
    type F = unsafe extern "system" fn(*mut JniEnv, jclass, jmethodID, *const JValue) -> jobject;
    let f = jni_fn!(env, F_NewObjectA, F);
    f(env, cls, mid, args.as_ptr())
}

unsafe fn string_value_of(env: *mut JniEnv, kind: Kind, value: JValue) -> jstring {
    let (sig, arg) = match kind {
        Kind::Boolean => (b"(Z)Ljava/lang/String;\0".as_slice(), JValue { z: value.z }),
        Kind::Byte => (b"(B)Ljava/lang/String;\0".as_slice(), JValue { b: value.b }),
        Kind::Char => (b"(C)Ljava/lang/String;\0".as_slice(), JValue { c: value.c }),
        Kind::Short => (b"(S)Ljava/lang/String;\0".as_slice(), JValue { s: value.s }),
        Kind::Int => (b"(I)Ljava/lang/String;\0".as_slice(), JValue { i: value.i }),
        Kind::Long => (b"(J)Ljava/lang/String;\0".as_slice(), JValue { j: value.j }),
        Kind::Float => (b"(F)Ljava/lang/String;\0".as_slice(), JValue { f: value.f }),
        Kind::Double => (b"(D)Ljava/lang/String;\0".as_slice(), JValue { d: value.d }),
        Kind::Ref => (b"(Ljava/lang/Object;)Ljava/lang/String;\0".as_slice(), JValue { l: value.l }),
        Kind::Void => return null_mut(),
    };
    vr(jni_invoke_static(env, b"java/lang/String\0", b"valueOf\0", sig, Kind::Ref, &[arg]))
}

unsafe fn j2n_concat(env: *mut JniEnv, segs: &[ConcatSeg], args: &[JValue]) -> jstring {
    let cls = find_class(env, b"java/lang/StringBuilder\0");
    if cls.is_null() {
        return null_mut();
    }
    let init = get_method_id(env, cls, b"<init>\0", b"()V\0");
    let append = get_method_id(env, cls, b"append\0", b"(Ljava/lang/String;)Ljava/lang/StringBuilder;\0");
    let to_str = get_method_id(env, cls, b"toString\0", b"()Ljava/lang/String;\0");
    if init.is_null() || append.is_null() || to_str.is_null() {
        return null_mut();
    }
    let sb = new_object_raw(env, cls, init, &[]);
    if sb.is_null() {
        return null_mut();
    }
    let empty = [JValue { l: null_mut() }];
    for seg in segs {
        let s = match *seg {
            ConcatSeg::Lit(lit) => new_string_utf_raw(env, lit),
            ConcatSeg::Arg(idx, kind) => {
                let arg = *args.get(idx).unwrap_or(&JValue { l: null_mut() });
                string_value_of(env, kind, arg)
            }
        };
        if s.is_null() {
            delete_local_ref(env, sb);
            return null_mut();
        }
        let append_args = [JValue { l: s }];
        call_virtual_raw(env, sb, append, append_args.as_ptr(), Kind::Ref);
        delete_local_ref(env, s);
        if !exception_occurred(env).is_null() {
            delete_local_ref(env, sb);
            return null_mut();
        }
    }
    let out = vr(call_virtual_raw(env, sb, to_str, empty.as_ptr(), Kind::Ref));
    delete_local_ref(env, sb);
    out
}

unsafe fn get_field_value(env: *mut JniEnv, obj: jobject, cls: jclass, comp: &RecordComp) -> JValue {
    let fid = get_field_id(env, cls, comp.name, comp.sig);
    if fid.is_null() {
        return JValue { l: null_mut() };
    }
    let v = field_get_raw(env, obj, fid, comp.kind, false);
    match comp.kind {
        Kind::Boolean => JValue { z: vi(v) as u8 },
        Kind::Byte => JValue { b: vi(v) as i8 },
        Kind::Char => JValue { c: vi(v) as u16 },
        Kind::Short => JValue { s: vi(v) as i16 },
        Kind::Int => JValue { i: vi(v) },
        Kind::Long => JValue { j: vl(v) },
        Kind::Float => JValue { f: vf(v) },
        Kind::Double => JValue { d: vd(v) },
        Kind::Ref => JValue { l: vr(v) },
        Kind::Void => JValue { l: null_mut() },
    }
}

unsafe fn j2n_record_to_string(env: *mut JniEnv, this: jobject, class_name: &[u8], comps: &[RecordComp]) -> jstring {
    let cls = find_class(env, class_name);
    if cls.is_null() {
        return null_mut();
    }
    let short = class_name
        .iter()
        .rposition(|&b| b == b'/' || b == b'$')
        .map(|i| &class_name[i + 1..])
        .unwrap_or(class_name);
    let mut head = Vec::with_capacity(short.len() + 2);
    head.extend_from_slice(without_nul(short));
    head.push(b'[');
    head.push(0);
    let mut labels: Vec<Vec<u8>> = Vec::with_capacity(comps.len());
    let mut args: Vec<JValue> = Vec::with_capacity(comps.len());
    for (i, comp) in comps.iter().enumerate() {
        let name = without_nul(comp.name);
        let mut label = Vec::with_capacity(name.len() + 4);
        if i > 0 {
            label.extend_from_slice(b", ");
        }
        label.extend_from_slice(name);
        label.push(b'=');
        label.push(0);
        labels.push(label);
        args.push(get_field_value(env, this, cls, comp));
    }
    let tail: &[u8] = b"]\0";
    let mut segs: Vec<ConcatSeg> = Vec::with_capacity(comps.len() * 2 + 2);
    segs.push(ConcatSeg::Lit(&head));
    for (i, comp) in comps.iter().enumerate() {
        segs.push(ConcatSeg::Lit(&labels[i]));
        segs.push(ConcatSeg::Arg(i, comp.kind));
    }
    segs.push(ConcatSeg::Lit(tail));
    j2n_concat(env, &segs, &args)
}

unsafe fn j2n_record_hash(env: *mut JniEnv, this: jobject, class_name: &[u8], comps: &[RecordComp]) -> i32 {
    let cls = find_class(env, class_name);
    if cls.is_null() {
        return 0;
    }
    let empty = [JValue { l: null_mut() }];
    let mut result: i32 = 1;
    for comp in comps {
        let v = field_get_raw(env, this, get_field_id(env, cls, comp.name, comp.sig), comp.kind, false);
        let part = match comp.kind {
            Kind::Boolean => if vi(v) != 0 { 1231 } else { 1237 },
            Kind::Byte | Kind::Char | Kind::Short | Kind::Int => vi(v),
            Kind::Long => {
                let x = vl(v) as u64;
                ((x ^ (x >> 32)) as u32) as i32
            }
            Kind::Float => {
                let f = vf(v);
                if f.is_nan() { 0x7fc0_0000u32 as i32 } else { f.to_bits() as i32 }
            }
            Kind::Double => {
                let d = vd(v);
                let bits = if d.is_nan() { 0x7ff8_0000_0000_0000u64 } else { d.to_bits() };
                ((bits ^ (bits >> 32)) as u32) as i32
            }
            Kind::Ref => {
                let o = vr(v);
                if o.is_null() {
                    0
                } else {
                    vi(jni_invoke_virtual(env, o, b"java/lang/Object\0", b"hashCode\0", b"()I\0", Kind::Int, &empty))
                }
            }
            Kind::Void => 0,
        };
        result = result.wrapping_mul(31).wrapping_add(part);
    }
    result
}

unsafe fn j2n_record_equals(env: *mut JniEnv, this: jobject, other: jobject, class_name: &[u8], comps: &[RecordComp]) -> u8 {
    if is_same_object(env, this, other) {
        return 1;
    }
    if other.is_null() {
        return 0;
    }
    let cls = find_class(env, class_name);
    if cls.is_null() || !is_instance_of(env, other, cls) {
        return 0;
    }
    let empty = [JValue { l: null_mut() }];
    for comp in comps {
        let fid = get_field_id(env, cls, comp.name, comp.sig);
        if fid.is_null() {
            return 0;
        }
        let a = field_get_raw(env, this, fid, comp.kind, false);
        let b = field_get_raw(env, other, fid, comp.kind, false);
        let eq = match comp.kind {
            Kind::Boolean | Kind::Byte | Kind::Char | Kind::Short | Kind::Int => vi(a) == vi(b),
            Kind::Long => vl(a) == vl(b),
            Kind::Float => {
                let x = vf(a);
                let y = vf(b);
                (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits()
            }
            Kind::Double => {
                let x = vd(a);
                let y = vd(b);
                (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits()
            }
            Kind::Ref => {
                let x = vr(a);
                let y = vr(b);
                if is_same_object(env, x, y) {
                    true
                } else if x.is_null() || y.is_null() {
                    false
                } else {
                    let arg = [JValue { l: y }];
                    vi(jni_invoke_virtual(env, x, b"java/lang/Object\0", b"equals\0", b"(Ljava/lang/Object;)Z\0", Kind::Boolean, &arg)) != 0
                }
            }
            Kind::Void => true,
        };
        if !eq {
            return 0;
        }
    }
    let _ = empty;
    1
}

#[inline]
fn is_cat2(v: V) -> bool {
    matches!(v, V::L(_) | V::D(_))
}

#[inline]
fn push_v(stack: &mut [V], sp: &mut usize, v: V) {
    stack[*sp] = v;
    *sp += 1;
}

#[inline]
fn pop_v(stack: &mut [V], sp: &mut usize) -> V {
    *sp -= 1;
    stack[*sp]
}

#[inline]
fn top_v<'a>(stack: &'a [V], sp: usize) -> &'a V {
    &stack[sp - 1]
}

#[inline]
fn op_pop2(stack: &mut [V], sp: &mut usize) {
    if is_cat2(stack[*sp - 1]) {
        *sp -= 1;
    } else {
        *sp -= 2;
    }
}

#[inline]
fn op_dup(stack: &mut [V], sp: &mut usize) {
    stack[*sp] = stack[*sp - 1];
    *sp += 1;
}

#[inline]
fn op_dup_x1(stack: &mut [V], sp: &mut usize) {
    let v1 = stack[*sp - 1];
    let v2 = stack[*sp - 2];
    stack[*sp - 2] = v1;
    stack[*sp - 1] = v2;
    stack[*sp] = v1;
    *sp += 1;
}

#[inline]
fn op_dup_x2(stack: &mut [V], sp: &mut usize) {
    let v1 = stack[*sp - 1];
    let v2 = stack[*sp - 2];
    if is_cat2(v2) {
        stack[*sp - 2] = v1;
        stack[*sp - 1] = v2;
        stack[*sp] = v1;
        *sp += 1;
    } else {
        let v3 = stack[*sp - 3];
        stack[*sp - 3] = v1;
        stack[*sp - 2] = v3;
        stack[*sp - 1] = v2;
        stack[*sp] = v1;
        *sp += 1;
    }
}

#[inline]
fn op_dup2(stack: &mut [V], sp: &mut usize) {
    if is_cat2(stack[*sp - 1]) {
        stack[*sp] = stack[*sp - 1];
        *sp += 1;
    } else {
        let v1 = stack[*sp - 1];
        let v2 = stack[*sp - 2];
        stack[*sp] = v2;
        stack[*sp + 1] = v1;
        *sp += 2;
    }
}

#[inline]
fn op_dup2_x1(stack: &mut [V], sp: &mut usize) {
    let v1 = stack[*sp - 1];
    if is_cat2(v1) {
        let v2 = stack[*sp - 2];
        stack[*sp - 2] = v1;
        stack[*sp - 1] = v2;
        stack[*sp] = v1;
        *sp += 1;
    } else {
        let v2 = stack[*sp - 2];
        let v3 = stack[*sp - 3];
        stack[*sp - 3] = v2;
        stack[*sp - 2] = v1;
        stack[*sp - 1] = v3;
        stack[*sp] = v2;
        stack[*sp + 1] = v1;
        *sp += 2;
    }
}

#[inline]
fn op_dup2_x2(stack: &mut [V], sp: &mut usize) {
    let v1 = stack[*sp - 1];
    if is_cat2(v1) {
        let v2 = stack[*sp - 2];
        if is_cat2(v2) {
            stack[*sp - 2] = v1;
            stack[*sp - 1] = v2;
            stack[*sp] = v1;
            *sp += 1;
        } else {
            let v3 = stack[*sp - 3];
            stack[*sp - 3] = v1;
            stack[*sp - 2] = v3;
            stack[*sp - 1] = v2;
            stack[*sp] = v1;
            *sp += 1;
        }
    } else {
        let v2 = stack[*sp - 2];
        let v3 = stack[*sp - 3];
        if is_cat2(v3) {
            stack[*sp - 3] = v2;
            stack[*sp - 2] = v1;
            stack[*sp - 1] = v3;
            stack[*sp] = v2;
            stack[*sp + 1] = v1;
            *sp += 2;
        } else {
            let v4 = stack[*sp - 4];
            stack[*sp - 4] = v2;
            stack[*sp - 3] = v1;
            stack[*sp - 2] = v4;
            stack[*sp - 1] = v3;
            stack[*sp] = v2;
            stack[*sp + 1] = v1;
            *sp += 2;
        }
    }
}

#[inline]
fn op_swap(stack: &mut [V], sp: &mut usize) {
    stack.swap(*sp - 1, *sp - 2);
}
"##;

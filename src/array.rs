//! Массив на диске. Паспорт:
//! кто: массив, который лежит в файле, а в память поднимается страницами, когда к ним обратились;
//! принимает: место в файле или обычные значения;
//! отдаёт: сплошной ряд значений; его можно менять и дописывать;
//! зовёт: -;
//! меняет: только свою копию страниц: файл остаётся прежним;
//! не делает: не пишет на диск и не проверяет содержимое;
//! при замене: содержимое обязано быть сплошным; там, где отображать нечем, служит обычный массив в памяти.
//!
//! Страницу, которую не меняли, система вправе забрать в любой момент и потом
//! прочесть снова. Изменённая страница становится своей и живёт в памяти до
//! нового снимка. За файлом оставлен запас адресов, поэтому дописанное
//! продолжает ряд без копирования.

use std::ops::{Deref, DerefMut};

/// Числа, у которых любой набор битов имеет смысл.
pub trait Plain: Copy + Default + Send + Sync + 'static {}
impl Plain for u8 {}
impl Plain for u32 {}
impl Plain for u64 {}

pub struct Array<T: Plain> { own: Vec<T>, #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))] map: Option<map::Map<T>> }

impl<T: Plain> Default for Array<T> { fn default() -> Self { vec![].into() } }
impl<T: Plain> From<Vec<T>> for Array<T> {
    fn from(own: Vec<T>) -> Self { Array { own, #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))] map: None } }
}
/// Копия всегда живёт в памяти.
impl<T: Plain> Clone for Array<T> { fn clone(&self) -> Self { self.to_vec().into() } }

#[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
mod map {
    use super::*;
    use std::{ffi::c_void, fs::File, os::fd::AsRawFd};
    extern "C" {
        fn mmap(at: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut c_void;
        fn mprotect(at: *mut c_void, len: usize, prot: i32) -> i32;
        fn munmap(at: *mut c_void, len: usize) -> i32;
        fn sysconf(name: i32) -> i64;
    }
    const RW: i32 = 3;
    const PRIVATE: i32 = 2;
    const FIXED: i32 = 0x10;
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "riscv64"))]
    const EMPTY: i32 = PRIVATE | 0x20 | 0x4000;
    /// Запас адресов на массив. Это не память: она появляется при записи.
    const ROOM: usize = 1 << 36;
    /// Место в файле кратно этому: подходит страницам любого размера.
    pub const STEP: usize = 1 << 16;
    const MORE: usize = 1 << 22;

    /// `at`: начало; `len`: сколько значений; `open`: сколько байтов открыто
    /// для записи; `file`: сколько байтов пришло из файла.
    pub struct Map<T> { at: *mut T, pub len: usize, open: usize, pub file: usize }
    // Память принадлежит одному массиву, как у Vec.
    unsafe impl<T: Send> Send for Map<T> {}
    unsafe impl<T: Sync> Sync for Map<T> {}

    impl<T: Plain> Map<T> {
        pub fn new(f: &File, off: u64, len: usize) -> Option<Map<T>> {
            let file = len.checked_mul(size_of::<T>())?;
            if off as usize % STEP != 0 || file > ROOM / 2 { return None }
            // SAFETY: адреса выбирает система, запас ничей; файл ложится внутрь
            // запаса. Выход за конец файла исключает проверка в `Array::map`.
            unsafe {
                let page = sysconf(30).max(4096) as usize;
                let at = mmap(std::ptr::null_mut(), ROOM, 0, EMPTY, -1, 0);
                if at as isize == -1 { return None }
                // Последняя страница файла доступна целиком, дальше закрыто.
                let m = Map { at: at as *mut T, len, open: file.div_ceil(page) * page, file };
                if file > 0 && mmap(at, file, RW, PRIVATE | FIXED, f.as_raw_fd(), off as i64) != at { return None }
                Some(m)
            }
        }
        pub fn slice(&self) -> &[T] {
            // SAFETY: первые `len` значений лежат в открытых страницах.
            unsafe { std::slice::from_raw_parts(self.at, self.len) }
        }
        pub fn slice_mut(&mut self) -> &mut [T] {
            // SAFETY: то же, и массив взят единолично.
            unsafe { std::slice::from_raw_parts_mut(self.at, self.len) }
        }
        pub fn push(&mut self, x: T) {
            let end = (self.len + 1) * size_of::<T>();
            if end > self.open { self.grow(end) }
            // SAFETY: место под значение только что проверено.
            unsafe { self.at.add(self.len).write(x) }
            self.len += 1;
        }
        fn grow(&mut self, need: usize) {
            let to = (need.max(self.open + MORE)).div_ceil(STEP) * STEP;
            assert!(to <= ROOM, "массив больше запаса адресов");
            // SAFETY: страницы внутри запаса, за файлом ничего нет.
            let bad = unsafe { mprotect((self.at as *mut u8).add(self.open) as *mut c_void, to - self.open, RW) };
            assert!(bad == 0, "система не дала памяти");
            self.open = to;
        }
    }
    impl<T> Drop for Map<T> {
        // SAFETY: запас взят в `new` и больше никому не отдан.
        fn drop(&mut self) { unsafe { munmap(self.at as *mut c_void, ROOM); } }
    }
}
#[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
pub const STEP: usize = map::STEP;
#[cfg(not(all(target_os = "linux", target_pointer_width = "64", target_endian = "little")))]
pub const STEP: usize = 1 << 16;

impl<T: Plain> Array<T> {
    /// Массив из файла. Там, где отображать нечем, он читается в память.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn map(f: &std::fs::File, off: u64, len: usize) -> std::io::Result<Array<T>> {
        let bytes = (len * size_of::<T>()) as u64;
        if off.checked_add(bytes).is_none_or(|e| f.metadata().map_or(true, |m| e > m.len())) { return Err(std::io::ErrorKind::UnexpectedEof.into()) }
        #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
        if let Some(m) = map::Map::new(f, off, len) { return Ok(Array { own: vec![], map: Some(m) }) }
        use std::io::{Read, Seek};
        let mut own = vec![T::default(); len];
        let mut f = f.try_clone()?;
        f.seek(std::io::SeekFrom::Start(off))?;
        // SAFETY: у `Plain` любой набор битов имеет смысл, длина та же.
        f.read_exact(unsafe { std::slice::from_raw_parts_mut(own.as_mut_ptr() as *mut u8, bytes as usize) })?;
        Ok(own.into())
    }
    pub fn push(&mut self, x: T) {
        #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
        if let Some(m) = &mut self.map { return m.push(x) }
        self.own.push(x)
    }
    pub fn extend(&mut self, x: &[T]) {
        #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
        if let Some(m) = &mut self.map { x.iter().for_each(|&x| m.push(x)); return }
        self.own.extend_from_slice(x)
    }
    /// Дополнить до длины `n`.
    pub fn fill_to(&mut self, n: usize, x: T) { while self.len() < n { self.push(x) } }
    /// Сколько байтов занято в памяти без возможности отдать.
    pub fn held(&self) -> usize {
        #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
        if let Some(m) = &self.map { return (m.len * size_of::<T>()).saturating_sub(m.file) }
        self.own.len() * size_of::<T>()
    }
    /// Те же значения байтами, как они лягут в файл.
    pub fn as_bytes(&self) -> &[u8] { bytes_of(self) }
}
pub fn bytes_of<T: Plain>(x: &[T]) -> &[u8] {
    // SAFETY: у чисел нет пустот, длина считается в байтах.
    unsafe { std::slice::from_raw_parts(x.as_ptr() as *const u8, size_of_val(x)) }
}
impl<T: Plain> Deref for Array<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
        if let Some(m) = &self.map { return m.slice() }
        &self.own
    }
}
impl<T: Plain> DerefMut for Array<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        #[cfg(all(target_os = "linux", target_pointer_width = "64", target_endian = "little"))]
        if let Some(m) = &mut self.map { return m.slice_mut() }
        &mut self.own
    }
}

/// Отметки: один бит на место.
#[derive(Clone, Default)]
pub struct Bits { pub words: Array<u64>, pub len: usize }
impl Bits {
    pub fn push(&mut self, x: bool) {
        if self.len % 64 == 0 { self.words.push(0) }
        self.len += 1;
        if x { self.set(self.len - 1, true) }
    }
    pub fn get(&self, i: usize) -> bool { self.words[i / 64] >> (i % 64) & 1 == 1 }
    pub fn set(&mut self, i: usize, x: bool) {
        assert!(i < self.len);
        let (w, b) = (&mut self.words[i / 64], 1 << (i % 64));
        if x { *w |= b } else { *w &= !b }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_mapped_array_grows_and_leaves_the_file_alone() {
        use std::io::Write;
        let p = std::env::temp_dir().join(format!("axmv2-array-{}", std::process::id()));
        // Длины вокруг границ страницы: там прячутся ошибки.
        for n in [0usize, 1, 1023, 1024, 1025, 4096, 16384, 16385, 100_000] {
            let was: Vec<u32> = (0..n as u32).collect();
            let mut f = std::fs::File::create(&p).unwrap();
            f.write_all(&vec![7; STEP]).unwrap();
            f.write_all(bytes_of(&was)).unwrap();
            // За массивом лежит чужое: дописанное обязано его перекрыть.
            f.write_all(&vec![9; 70_000]).unwrap();
            let f = std::fs::File::open(&p).unwrap();
            let mut a: Array<u32> = Array::map(&f, STEP as u64, n).unwrap();
            assert_eq!(&a[..], &was[..]);
            for i in 0..50_000 { a.push(i) }
            if n > 0 { a[0] = 77 }
            assert_eq!(a.len(), n + 50_000);
            assert!(a[n..].iter().enumerate().all(|(i, &x)| x == i as u32));
            let b: Array<u32> = Array::map(&f, STEP as u64, n).unwrap();
            assert_eq!(&b[..], &was[..], "файл не тронут");
            assert!(Array::<u32>::map(&f, STEP as u64, 1 << 20).is_err(), "за конец файла нельзя");
        }
        let _ = std::fs::remove_file(p);
        let mut b = Bits::default();
        for i in 0..1000 { b.push(i % 7 == 0) }
        b.set(3, true); b.set(7, false);
        assert!((0..1000).all(|i| b.get(i) == (i == 3 || i != 7 && i % 7 == 0)));
    }
}

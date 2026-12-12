//! Main-thread harness: real winit window, worker, idle wake and redraw.
fn main() {
    atoms_on_wgpu::worker::run(true).expect("worker wake acceptance");
    println!("worker wake: fresh tree and scene after 3 worker batches; returned to Wait");
}

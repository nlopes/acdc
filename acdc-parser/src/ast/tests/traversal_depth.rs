//! Structural traversal keeps its pending work on the heap.
//!
//! Parsing a tree this deep takes far longer than walking it, so the test
//! builds the nesting directly.

use crate::{Block, Location, Open, Paragraph, ast::BlockRef};

type Error = Box<dyn std::error::Error>;

#[test]
fn deep_traversal_uses_a_heap_stack_and_can_cross_threads() -> Result<(), Error> {
    fn shared<T: Send + Sync>(value: T) -> T {
        value
    }
    let mut tree = Block::Paragraph(Paragraph::new(Vec::new(), Location::default()));
    for _ in 0..2048 {
        tree = Block::DelimitedOpen(Open::new(
            vec![
                tree,
                Block::Paragraph(Paragraph::new(Vec::new(), Location::default())),
            ],
            Location::default(),
        ));
    }
    let result: Result<usize, Error> = std::thread::scope(|scope| {
        let nodes = shared(BlockRef::from(&tree).descendants());
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn_scoped(scope, move || nodes.count())?
            .join()
            .map_err(|_| "traversal thread panicked".into())
    });
    // Drop the tree on a large stack, so the test measures traversal stack use only.
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || drop(tree))?
        .join()
        .map_err(|_| "drop thread panicked")?;
    let count: usize = result?;
    assert_eq!(count, 4096);
    Ok(())
}

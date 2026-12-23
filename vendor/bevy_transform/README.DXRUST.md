# bevy_transform 0.20.1, with DX RUST's changes

`src/systems.rs` only:

- `mark_dirty_trees` walks the moved entities in order on its own thread. Bevy starts a producer / traversal / consumer
  pipeline across every worker, which costs far more than the work itself for the thousand or so entities a frame
  of this game moves. `DXVIEW_PARALLEL_MARKS=1` = Bevy's way.
- `propagate_parent_transforms` uses one helper beside the calling thread. Bevy starts a worker per thread, and each spins
  on the queue's lock until the last piece of work is done. `DXVIEW_TRANSFORM_HELPERS=n` sets the number (99 = Bevy's).

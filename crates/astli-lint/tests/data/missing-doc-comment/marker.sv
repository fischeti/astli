// option: marker //!
// A project's own marker; `///` is then a plain comment.
//! Documented.
module marker #(
  //! Documented.
  parameter int A = 1,
  /// Not documented.
  parameter int B = 2
);
endmodule

/// Not documented.
module other;
endmodule

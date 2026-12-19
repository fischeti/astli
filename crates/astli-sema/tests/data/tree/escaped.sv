// A name that is no plain identifier is written escaped, so that a path
// through the tree is one path only: the instance `\a.b ` is not the
// instance `b` in the block `a`. A name a plain identifier spells is
// written plain, as `\plain ` is the name `plain`, and a keyword's
// spelling is escaped.
module leaf;
endmodule

module top;
  leaf \a.b ();
  leaf \plain ();
  begin : a
    leaf b ();
  end
  begin : \module
    leaf \c[0] ();
  end
endmodule

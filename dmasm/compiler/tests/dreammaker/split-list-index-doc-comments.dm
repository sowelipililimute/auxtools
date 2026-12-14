// Guards: doc comments on their own line before the closing `]` of a split list index
/proc/t01(list/l)
	l[1
	/// before the close
	] = 2
/proc/t02(list/l)
	l[1
	/// one
	/// two
	] = 3
/proc/t03(list/l)
	l[1
			/// indented further
	] = 4
/proc/t04(list/l)
	l[1
/// at column 0
	] = 5
/proc/t05(list/l)
	l[1
	/** block */ ] = 6
/proc/t06(list/l)
	l[
	/// after the open
	1] = 7

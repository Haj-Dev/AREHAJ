import 'package:flutter/material.dart';

import 'register/register.dart';

void main() => runApp(const MyApp());

class MyApp extends StatelessWidget {
  const MyApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      initialRoute: '/register',
      routes: {
        '/register': (_) => const RegisterPage(),
        '/login': (_) => const Scaffold(body: Center(child: Text('Login'))),
      },
    );
  }
}
